# One UI, two targets: OpenIDEA on nsh

Closes #<n>

<!-- Remove the line above unless this resolves an issue. -->

Ports OpenIDEA's UI to [nsh](https://github.com/longbridge/nsh). One TSX codebase now renders the
workbench in a native macOS window (`nsh package --target macos`) and packages to the static bundle
`openidea-server --web` serves. It replaces both existing frontends: the React UI inside the Tauri
window and the UI the web server serves today.

The Rust backend is untouched except where a served client genuinely could not reach a capability.
All 45 tool windows are ported.

## What is in it

- **Workbench shell**: islands layout, left/bottom/right stripes, docking and layout persistence,
  application menu, compact (phone) composition, native editor over `doc_open`/`doc_edit`/`doc_save`,
  one WebSocket to `openidea-server`.
- **45 of 45 tool windows**, one file each in `nsh/src/panels/`, each checked against its
  `src/features/<x>/` reference and driven against a real server.
- **Backend, only where needed**:
  - `ide-host/src/ops/profiler.rs`, `ops/android.rs`: the profiler and device-log commands were
    `#[desktop_command]` in `src-tauri` because they read `AppState`; everything they need is on
    `Host`, so they now answer for a served client too. The web dispatcher's always-empty
    `android_devices` stub is gone, so the real answer reaches a browser.
  - `ide-host/src/ops/ports.rs` and a `/api/port/<remote_port>/<rest>` proxy in the web server: the
    desktop forwards a remote port to its own loopback from a tunnel in `AppState`, which a served
    client can neither open nor reach. The web server is now the publishing mechanism; it strips
    `host`, `connection`, `upgrade`, `cookie` and the `token` parameter, and sits behind the same
    auth gate as `/api/ws`.

## How it was verified

Evidence comes from the final branch, on one served bundle against a real `openidea-server`
(protocol 5) plus the native target.

- **All 45 windows open** in a headless Chromium against the served bundle: `problems: none`,
  `missing resources: none`, `page errors: none`.
- **Real data, not mocks**: GitHub Issues and GitHub Actions list the repository's own issues, runs,
  jobs and job log through `gh_*`; the Profiler produced a real profile of the project's own
  `pnpm run build` config (`node --cpu-prof · 3.28 s`, functions ranked by self time).
- **Native target**: `OpenIDEA.app` built from the same source and driven; typing lands in the
  buffer, `mod+s` reaches `doc_edit` + `doc_save`, and the file on disk contains the text.
- **Defects found and fixed while verifying** (each with a test or a wire probe, recorded in
  `docs/panel-audit.md`): request ids collided backend-wide; `sbt_sync` sent `request: null` where a
  `RequestId` is required; three menu actions called commands with no arguments (`doc_autosave`,
  `doc_reload_from_disk`, `index_set_paused`); panels leaked backend jobs and PTYs on unmount; the
  socket never reconnected after a server restart; the notification store kept no history, so the
  Notifications window would always have been empty.
- **Gates**: `cargo test -p ide-host -p ide-ssh` (lib 1213 passed; integration 651 passed at
  `--test-threads=4`), `cargo clippy -p ide-host --all-targets -- -D warnings`, `cargo fmt --all
  --check`, `nsh check`, `nsh test`, `pnpm lint` (0 errors), `pnpm typecheck`, `pnpm format:check`,
  `pnpm knip`.

Two honest limits, both written down rather than papered over: a balloon's rendering was verified
once with a temporary trigger that was then reverted (a test's `notify` reaches the test's own bundle,
not the app under test); and with no `adb` and no SSH host on this machine, the Logcat and Ports
windows were verified on their real empty and error paths, not their populated ones.

## Scope notes for review

- `nsh/` is linted by the repo gate. Its panel directory carries four rule overrides with the reason
  beside each: six `await`s inside loops are ordered work, and `react/static-components`,
  `react/immutability`, `react/globals` assume React's re-run-the-body model, which nsh does not have.
- The Tauri app is untouched and still builds, so both can run side by side during review.
- `docs/plan-nsh-port.md` records the command inventory per family, the corrected deferrals and the
  Ports design; `docs/panel-audit.md` records the panel audit, every fixed defect, and the
  verification traps worth knowing.
