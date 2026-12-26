# Panel audit (mechanical, run on the merged tip)

- 39 panels, 12,301 lines.
- Commands called: 102 distinct names across all panels. All 102 are registered by `#[command]`
  in `crates/ide-host/src/ops/**` or by the web dispatcher; two apparent misses were my regex
  (`docker_compose_op` has a multi-line signature) and a type literal (`"incoming"`), not defects.
- Zero hex colour literals in panel code.
- Subscriptions: 24 panels subscribe with `onEvent`. Every one tears down: either
  `effect(() => onEvent(...))`, or `const off = onEvent(...)` returned from the effect, or
  `cleanup(onEvent(...))`. Checked by three patterns plus one runtime test: switching panels six
  times left the Git panel's rendered text identical (1085 chars before and after), so handlers
  do not accumulate.
- No `setInterval` anywhere in panel code.

## Review round (two independent reviewers, findings carried out)

Everything below was verified in the code or on the wire before being changed; four reviewer
claims turned out to be my own harness errors and are noted at the end.

Fixed:

- `agents.tsx`: a failed `agent_subscribe` left `subscribed = true`, disabling the panel for the
  session; the subscription also survived the window. It now resets on error and calls
  `agent_unsubscribe` from the effect teardown (seen on the wire when the window is replaced).
- `endpoints.tsx`: the `finally` cleared the sending flag unconditionally, so a Stop-then-Send let a
  stale request re-enable the button; the owning request clears it now.
- `database.tsx`: leaving the panel left an in-flight query running and a server-side cursor open;
  unmount now stops the query, cancels the page and releases the result.
- `databaseOutput.tsx`: a console run kept executing after the panel closed; unmount cancels it.
- `terminal.tsx`: `cleanup(close)` no-oped while `term_spawn` was in flight, so the PTY spawned and
  was never killed; a `closing` flag kills it on resolve (verified: `term_kill` sent on replacement).
- `notebook.tsx`: a running cell was not cancelled on unmount; it is now.
- **Request ids were per panel.** `ide-host/src/requests.rs` keeps one map and `begin` cancels an
  existing id, so seventeen panels counting from 1 could cancel each other's work. All panels now
  take ids from `nextRequestId()` in `platform/ipc.ts` (22 call sites); on the wire a Duplicates run
  sends id 5, not 1.
- `sbt.tsx`: `sbt_sync` was called with `request: null` and the channel key `on_progress`; the Rust
  signature takes a `RequestId` and `onProgress`, so progress line and cancellation never worked.
- `services.tsx`: `void containerOp(...)` had no `catch`, so a failed start/stop was an unhandled
  rejection with no message; it now reports through the connection's own error field.
- `find.tsx`, `todo.tsx`, `inspection.tsx`: the error path set `failure` (and `scanning`) without
  checking the request id, so a superseded run could overwrite the live one's state.

Not defects (checked, not changed): the `effect(() => onEvent(...))` idiom and its `return` /
`cleanup(...)` variants all tear down correctly; Database Output appearing closed on alternate
stripe clicks is `toggleWindow`, which hides the active window, not a panel bug; my earlier
"empty panel" readings were the same toggle; `docker_compose_op` and `"incoming"` were false
positives from my grep, not missing commands.

## The one platform-level finding

`ipc.ts` marked the status `reconnecting` when the socket closed and nothing ever retried, so a
server restart (or a sleeping laptop) left every panel answering `unavailable` until a reload. The
socket now reconnects with a doubling delay capped at 8s, giving up after 8 attempts, and resets the
counter on a successful hello.

Verified by killing the server under a live page and starting it again on the same port: the page
stopped reporting `connected`, then reported `connected` again with the project tree reloaded and no
page reload.

## Lint coverage for `nsh/`

`nsh/` had been in the lint config's `ignorePatterns`, an exclusion I added myself without saying
why, so the repo gate never saw the shell's code. Removing it surfaced 23 findings. Sixteen were
real and are fixed: dead `seq` counters left by the request-id refactor, unused imports and type
aliases, an unused loop label, and an `onChange` parameter. The expanded-folder refresh in
`remoteHost.tsx` awaited one folder at a time and now runs them together.

The 7 that remain are deliberate, and are switched off for `nsh/src/panels/**/*.tsx` only, with the
reason next to the rule: six `await`s inside loops are ordered work (recursive directory walks that
share an accumulator, per-source console fetches whose completion order is the display order), and
`react/static-components`, `react/immutability`, `react/globals` assume React's re-run-the-body
render model, which nsh does not have.

Result: `pnpm lint` covers `nsh/` alongside the rest of the repo, 0 errors and 0 warnings in `nsh/`.

## The web bundle had no icon

Every load of the served page asked for `favicon.ico` and got a 404, the one entry in the sweep's
console output. `nsh` writes a favicon, an `apple-touch-icon` and the manifest's icons from the
app's icon, and this app declared none, so the manifest shipped `"icons": []`.

`nsh.json` now names `icon.png` (OpenIDEA's own 512 px icon, copied from `src-tauri/icons`), which
both targets read: the web bundle carries `icons/32`, `180`, `192` and `512`, the page links the
favicon and touch icon, and `OpenIDEA.app` gets `AppIcon.icns`. Re-swept the 39 panels on the
rebuilt bundle: no failed requests, no page errors.

Commands that package the app no longer need `--icon`: the setting lives in `nsh.json`.

## Three windows I had wrongly deferred

The catalogue was audited twice for the 45 entries, but the deferral _reasons_ were only ever
checked by name. Re-probing them on the wire (protocol 5, `openidea-server --web --project .`)
found two were wrong and one was wrong in a different way:

| claim                                               | reality                                                                                                                                                                                                       |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| "no `github_*` command exists on any dispatcher"    | True and irrelevant: the commands are `gh_*`. `gh_availability` returns the repository and login, `gh_api` returns REST text. Ported GitHub Issues and GitHub Actions.                                        |
| "no notification command and no notification event" | True, and the window never needed one: the reference fills it from an in-process store. nsh has the same store, so it is ported from that.                                                                    |
| "no `profiler_*` command"                           | Confirmed: `profiler_prepare`/`profiler_collect` live in `src-tauri/src/commands/profiler.rs` as `#[desktop_command]` and answer `kind: unavailable`; `ide-host` never touches `ide_profiler`. Still blocked. |

The lesson recorded here: **a name-prefix grep is not evidence.** `gh_*` versus `github_*` cost this
port two windows, and the check that settles it is a live invoke, where a registered command answers
a semantic error (`argument request: missing field endpoint`) and an unregistered one answers
`command X is not available`.

Ported in this pass, one file each, then verified together: `githubIssues.tsx` (state and quick
filters, `repos/o/n/issues`, `search/issues` once the text is non-empty, PR rows from the issues
endpoint filtered out), `githubActions.tsx` (runs, branch filter, jobs, job log, run-level re-run),
`notifications.tsx` (history newest first, unread count, per-item and clear-all, actions). The
notification store grew history beside the balloons: a balloon going away marks the record read
instead of deleting it.

Fixes I made to the workers' output after reviewing it, rather than accepting it:

- The issues search joined raw terms with `+`, so a `&`, `#` or `+` in the query ended the `q`
  parameter early. Each term now goes through `encodeURIComponent`.
- A refused `openUrl` was swallowed by `.catch(() => {})`; it now reports through `notify`.
- The balloon stack dismissed on any press of the balloon itself, which made its own action buttons
  unusable. It now has a real dismiss button and renders each action as a button.
- The notifications panel used `text-info`/`text-warning`/`text-danger`/`bg-bg-control`, none of
  which are nsh tokens, and stacked rows outside a `List`, so a long history never scrolled.

Verified on one served bundle on the `openidea` repo: 42 windows open, none showing a placeholder,
no page errors, no failed requests.

## What the notification tests can and cannot prove

`nsh/notifications.test.tsx` covers the store behind the Notifications window, with three tests
that pass: a balloon going away keeps the record and marks it read (the regression that would
have made the window useless), newest first with the window's own dismiss as the only delete, and
the 200-entry bound.

The two render tests I wrote first failed, and the failure is worth recording rather than hiding:
a test's `notify` call reaches the store in the _test's_ bundle, not the app `open()` started, so a
balloon cannot be raised from the test process. There is no `app.eval`, and the menu is native
(it is not in the served page's DOM), so no step a served page can take hits a code path this port
raises a balloon from. A balloon cannot be raised from a step a served page can take, so it was verified once with a
temporary `notify({ kind: "error", text: "Proof: term_spawn failed", actions: [{ label: "Retry" }] })`
at the end of `App.tsx`, reverted immediately after (the committed tree has no such call):

- the balloon drew its text, its ✕ (`Dismiss notification`) and its `Retry` button;
- pressing ✕ removed the balloon;
- the Notifications window then listed `1 unread`, `Error`, the time, `unread`, the text and
  `Retry`, from the same record.

That closes the gap: the balloon's pixels, its action, its dismiss and the window's read of the same
store are all seen working, not inferred from passing unit tests.

## Three menu actions called commands with the wrong arguments

`src/platform/actions.ts` registered three actions as "just call this command": `file.saveAll` ->
`doc_autosave`, `file.reloadFromDisk` -> `doc_reload_from_disk`, `invalidateCaches` ->
`index_set_paused`. Checked against the Rust signatures, all three were wrong, and each would have
failed the server's argument check the first time a user chose it:

- `doc_autosave` and `doc_reload_from_disk` take `doc: DocId`; the table passed `{}`.
- `index_set_paused` takes `id: TaskId` and `paused: bool`; the table passed `{}`.

The two document actions now name the open buffer (`openDocument()?.id`) and do nothing when no
document is open, which is what their reference actions do. `invalidateCaches` is dropped with the
reason in a comment: no panel here starts a scan with a task id, so it could only ever fail.

Verified live on the served bundle against a real server, opening a real file: with its id,
`doc_autosave` answers `true` and `doc_reload_from_disk` answers success; with the old empty
arguments the same call answers `argument doc: invalid type: null, expected u32`.

This is the same class of defect the protocol review found in `sbt.tsx` (a `request: null` sent where
the command takes a `RequestId`), and it survived that review because the table's shape makes the
arguments invisible. Arguments belong next to the command they call.

## Two defects found by driving the wires, not by reading them

Both were found on a served bundle against a real server while proving wave 9's wires, and neither
is visible in a type check.

**A project switch re-rooted the backend and left the window on the old project.** `open_project`
was only ever called at boot, so `file.openRecentProject` reported success while the header, the
tabs and the tree kept the previous project. `nsh/src/platform/session.ts` now owns the switch
(close the tabs, guarded so a cancelled save leaves the project as it was, then `open_project`, then
the root signal). The tree had a second defect behind the first: its row component destructured
`props.row` once, and nsh's `List` recycles cells, so the new project's rows were computed correctly
(the root signal and `visible()` both showed `go.mod, cmd, internal`) and then drawn into cells that
had cached the old file names. Rows now take the accessor, not the value.

**Three shortcuts that only make sense in the editor never fired there.** nsh hands the focused text
field every key that types, moves the caret or deletes, and the native editor binds `mod+l` itself
(select line). So `code.unwrap`, `navigate.findAction` and `navigate.gotoLine` were dead exactly
where they are used, while the same chords worked from a dialog that had focus. `Binding` gained
`always` and `overFocused`, the three bindings pass them, and `keymap.test.ts` pins the options so
the pair cannot be dropped again. Proven from editor focus: the palette opens, Go to Line opens its
dialog and jumps to 4:9, Unwrap opens its picker and rewrites the buffer.

## Two verification traps worth keeping

Both cost real time this session and neither is obvious from the code.

**A stale server binary looks exactly like a missing command.** Two workers verified against
`~/.jcode/scratch/nsh-verify/bin/openidea-server`, a copy staged earlier so nobody rebuilt a 620 MB
binary. Commands added since then answered `command X is not available`, which reads as "the backend
work was not done" rather than "this binary predates it". The staged copy now matches this worktree's
`target/debug/openidea-server`; if commands go missing again, compare the binary before doubting the
code.

**A build cache can break a test fixture.** `fixtures/rust-app/target` had become a symlink into the
`mbx` cargo cache. `vcs_flow.rs` copies that fixture with `std::fs::copy`, which fails on a symlink,
and the failure surfaces as `Os { code: 2, NotFound }` inside the copy helper, nowhere near the cause.
The helper now follows a symlink that resolves and skips one that dangles; proven by recreating a
dangling `target` and rerunning the two tests, which pass.

**A parallel test suite fails on machine load, not on logic.** `cargo test -p ide-host` failed
`remote_daemon::a_phone_pairs_with_the_remote_host_without_a_desktop_grant` ("backend did not shut
down: Elapsed") while every other test passed. That file is untouched by this branch, the test passes
alone in 10 s, and the whole integration suite is green with `--test-threads=4` (651 passed) where it
fails at the default thread count. Its 15 s shutdown wait is simply too short when 650 tests run at
once on this machine. Recorded rather than silently retried: a green run means less if the flag that
made it green is not stated.
