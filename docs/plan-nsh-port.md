# OpenIDEA on Native Shell (nsh): port plan

Status: plan, evidence-backed. Written before any product code change.
Branch: `feat/nsh-shell`. Inventory: `~/.jcode/scratch/nsh-port/inventory-ui.md`,
`~/.jcode/scratch/nsh-port/inventory-ipc.md`.

## Goal

Serve the OpenIDEA UI from a backend to a browser, and run the _same_ UI code natively on macOS
(GPUI or AppKit family), with mobile-friendly layout on the web. One UI codebase, several
render targets.

It replaces **both** UIs, not just the desktop one: the React UI inside the Tauri window and the
UI `openidea-server --web` serves today. After the port there is one UI codebase and two ways to run
it, not two codebases.

## Who runs what: three pieces, three artefacts

The pieces are the same pieces as today. Only the UI code changes.

| Piece  | What it is                                                      | Where it runs               | Changed by this port      |
| ------ | --------------------------------------------------------------- | --------------------------- | ------------------------- |
| UI     | nsh TSX, one source                                             | native window, or a browser | new code, replaces `src/` |
| Server | `openidea-server` (same `ide-*` crates, same `api/ws`)          | a process next to the UI    | no                        |
| Engine | the crates behind the server: LSP, DAP, terminals, git, plugins | in that process             | no                        |

Three artefacts come out of it:

1. **Web, nothing installed on the client.** `nsh package --target web` writes a static bundle;
   `openidea-server --web --web-dir <that bundle>` serves it. A browser, a phone, a tablet or a
   remote machine reaches it over HTTP. Verified here: port 8940 serves the nsh bundle and the page
   is titled OpenIDEA with `nsh.*.js` assets.
2. **Desktop, remote backend.** `nsh package --target macos` (or `windows`, `linux`, `gpui`) writes
   a native `.app`; it connects to an `openidea-server` elsewhere, with `OPENIDEA_SERVER` /
   `OPENIDEA_TOKEN` or the launch parameters. This is the current remote-development shape.
3. **Desktop, self-contained.** The same `.app` with an `openidea-server` next to it, started by the
   app itself. Today `pnpm dogfood:local` does exactly this with the Tauri app: it builds the
   `openidea-server` binary and the UI, and ships both. The nsh version of that task builds
   `openidea-server` and `nsh package --target macos` instead of `pnpm tauri build`, and runs both
   from one folder.

What nsh does **not** do today, checked in its docs, so it is not a plan assumption: it has no
sidecar mechanism for putting a second binary inside a packaged `.app` (`nsh package` writes the app
and its assets, `docs/dev/tooling.md`). The two open routes for artefact 3, both inexpensive:
place `openidea-server` beside the `.app` in the same distribution folder and have the app start it
through the `process` capability nsh already grants (`process.execute`, desktops only,
`docs/dev/sandbox.md`), or link the server crates into the nsh Rust app (`nsh init --template rust`,
`nsh.json` `"dependencies"`) and start it in-process. Which one is a Phase 4 decision, not a
blocker: artefacts 1 and 2 need neither.

The backend is never rewritten in TSX. It is Rust and it stays Rust: the port moves the UI off the
webview, not the code intelligence off the crates.

## What was measured, not assumed

| Claim                                                      | Evidence                                                                                                                                                                                                                                                             |
| ---------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The backend already accepts a non-Tauri UI                 | `src/platform/webBridge.ts` shims `window.__TAURI_INTERNALS__` over the `api/ws` WebSocket; `openidea-server --web` implements `hello/ready`, `invoke/response`, `channel/channelEnd`, `event`, `superseded`. 1015 project commands + 74 web shims are served today. |
| The current web UI really runs over that transport         | Started `openidea-server --web --port 8931 --web-dir ./dist --project ./fixtures/rust-app`; `?token=` sign-in returns 302 + cookie; page loads.                                                                                                                      |
| An nsh macOS window runs real OpenIDEA                     | Probe app (`~/.jcode/scratch/nsh-study/probe/webhost`): native nsh title band + a `<WebView>` with `flex: 1` shows the full workbench (tool-window stripes, toolbar, empty-editor hints, status bar) inside a native AppKit window. Screenshot `/tmp/nsh-oi.png`.    |
| The same TSX runs on the web and GPUI targets              | `nsh test App.tsx --target web` and `--target gpui` both pass with the identical `App.tsx`.                                                                                                                                                                          |
| A WebView must be given its own size                       | 900x600 parent + unsized `<WebView>` painted nothing; `style={{ flex: 1 }}` painted the page. nsh's own gallery always sets a height on `<WebView>`.                                                                                                                 |
| Native editor exists                                       | `nsh/base` `Editor`: rope buffer, multi-caret, folding, soft wrap, find/replace, diagnostics, decorations, completions, hover/definition/code-action hooks, semantic-token decorations, 56 built-in languages.                                                       |
| Native terminal exists                                     | `nsh/base` `Terminal`: own VTE emulator, virtualized rows, `write`/`onData`; app connects it to a PTY.                                                                                                                                                               |
| Native primitives that replace DOM geometry                | `onLayout`, `Scroll`/`List` (virtualized), `DataTable`, `Tree`, `DockArea`/`ResizablePanelGroup` with the gpui-base persisted format, `Dialog`/`Overlay`, `Command` palette, `MenuBar`, `TitleBar`, `StatusLine`, `Tooltip`, `Popover`, `Toast`, `SplitView`.        |
| A GPUI port of OpenIDEA already exists in another worktree | `worktrees/openidea/gpui`: `crates/ide-gpui` (8k LOC) + `crates/ide-gpui-shell` (332k LOC) covering editor, agents, database, debugger, git, diff, settings, menus.                                                                                                  |

## Decision: three layers, one UI source

1. **Backend** (unchanged): `ide-*` crates behind `openidea-server`. Already serves the whole
   command surface over one WebSocket. This is the web server _and_ the native client's engine.
2. **UI**: OpenIDEA's screens written once in nsh TSX (or Rust components where hot paths demand
   it), rendering to native views on macOS and to the DOM on web. Layout adapts per idiom
   (`idiom()`): desktop workbench, phone tabbed shell.
3. **Surfaces nsh cannot draw natively**: web-only content (plugin webviews, MDX sandbox, Flutter
   DevTools, web preview) stays a `<WebView>`; on the web target it is an `<iframe>`.

The Tauri app is not touched. The nsh app is a second client of the same backend, so both can run
side by side and be compared screen by screen.

The same sentence, said precisely, because it decides the whole plan: the nsh app is a second
_implementation_ of the UI, and the only client of the backend once the port lands. It is directly
the two production targets: the native desktop app and the UI the web server serves.

## Why not "wrap the existing React UI and ship it everywhere"

That is what the probe does today and it works, but it fails the goal: one wrapped webview per
window cannot be mobile-friendly, cannot use native menus/scroll/inertia/IME per platform, and
keeps 1.1M LOC of DOM-dependent code (CodeMirror, xterm, portals, `getBoundingClientRect` 363x,
`ResizeObserver` 149x) as the load-bearing layer. It is the fallback, not the target.

## Phases

Each phase is independently shippable and verifiable.

### Phase 0 - shell (done as a probe, now productised)

Scaffold `nsh/` in the repo: `nsh.json` (capabilities, `singleInstance`), `App.tsx` root,
`src/ui/` token layer generated from `src/styles/tokens.css`, `src/platform/` transport that speaks
the `api/ws` protocol natively (WebSocket + QuickJS, no `window.__TAURI_INTERNALS__`).
Exit: `nsh run --target macos` shows chrome and talks to the backend; `nsh package --target web`
serves the same tree.

### Phase 1 - chrome and frame

Title bar (traffic-light inset, drag region, toolbar groups), window group tabs, status bar with
overflow, tool-window stripes with docking and layout persistence (`DockArea`), notifications,
overlay host, dialogs, quick switch, command palette, keymap with `when` clauses.
Menus: port `crates/ide-host/src/menu.rs` (13 menus, 373 items) to `set_application_menu` for the
macOS menu bar and `MenuBar` for Win/Linux-style bars.
Exit: a workbench that opens, docks, resizes, and quits like the reference, no panel content yet.

### Phase 2 - text surfaces

Editor on nsh `Editor` with the LSP hooks wired to the existing backend commands (completion,
hover, definition, code actions, diagnostics, semantic tokens, inlay hints as decorations,
code lens as blocks, folding ranges, breadcrumbs as decoration labels).
Terminal on nsh `Terminal` + `term_spawn`/`term_attach`.
Diff and merge on `DiffView`.
Exit: open a file, edit with completion and diagnostics, run a command in a terminal, review a diff.

### Phase 3 - panels

**Both targets build from the same source, and both have been run.** `nsh package --target web`
produces a 16 MB static bundle (served by `openidea-server --web --web-dir`); `nsh package --target
macos` produces a 26 MB `OpenIDEA.app` (unsigned; `--sign` needed before distributing) from the same
`src/`, with no per-target code.

The packaged app runs against a served server (`OPENIDEA_SERVER=http://127.0.0.1:8934`). Driven by
pointer in Islands Dark at 1200x832, it: rendered the project tree and `connected`; opened the Run
tool window from the stripe with its Run button and empty state; and opened `Cargo.lock` in the
editor with line numbers, syntax colouring and a tab titled with the file. So the native shell
renders, its panels mount and its pointer path works.

**One native defect was found and fixed: typing into the editor did nothing.** Clicking a text line
and typing left the text unchanged and the tab without `modified`. It was specific to the editor, not
the shell: typing into the Run window's configuration input in the same native window worked, so key
events reached the app and plain inputs focused, while `EditorArea`'s nsh `Editor` never took the
focus on a click. Cause: nsh's editor types into an invisible native input sink and takes keys only
while that sink has the focus (`docs/dev/editor.md`), and the editor was mounted without `autoFocus`.
`EditorProps` documents `autoFocus` as "takes the focus when it appears", so `EditorArea` now passes
it, and the editor appears with each document.

Verified on the rebuilt app, frontmost, then the user's app restored: opening `Cargo.toml` and typing
`FOCUSOK` put the text in the buffer and the tab showed `modified`; `mod+s` then wrote the buffer
through `doc_edit` + `doc_save`, the file on disk contained the typed text (reverted afterwards), and
the tab cleared its `modified` marker. Typing, editing, the save shortcut and the dirty state all work
in the native window.

Narrow widths are checked on the web bundle: 390x844 falls into the compact layout (bottom tab bar,
no horizontal overflow), 820x640 and 1600x900 lay out the full workbench with no overflow.

Project tree (`Tree`), search (`Command` + `List`), problems, todo, VCS log, run/build consoles,
database grid (`DataTable`), http client, coverage, services, dependencies.
Parallelisable per panel: each panel is one nsh module with no shared file.
Exit: every tool window in the inventory list has a native implementation or is explicitly deferred.

**What the wire actually offers.** 941 commands are registered by `#[command]` in
`crates/ide-host/src/ops/**` and reachable from a served client; the count per window family decides
which windows can be ported at all:

| family                                                    | commands   | note                                         |
| --------------------------------------------------------- | ---------- | -------------------------------------------- |
| `vcs_*`                                                   | 156        | git tool window, compare, commit             |
| `agent_*`                                                 | 136        | agents                                       |
| `lsp_*`                                                   | 76         | usages, hierarchy, inspection, documentation |
| `debug_*`                                                 | 66         | debug                                        |
| `db_*`                                                    | 58         | database                                     |
| `run*`, `term_*`                                          | 49, 11     | run, terminal                                |
| `doc_*`                                                   | 25         | editor buffers, not the Documentation window |
| `notebook*`                                               | 16         | notebook                                     |
| `maven_`, `gradle_`, `sbt_`, `unity_`                     | 9, 6, 3, 9 | build tools, Unity                           |
| `http*`                                                   | 9          | http client: execute, environments, curl     |
| `debug_heap*`                                             | 8          | profiler's memory side only                  |
| `android*`                                                | 8          | preview and modules                          |
| `coverage*`, `analysis_locate_duplicates`, `plots_delete` | small      | one command each plus the pairing stream     |

Re-probing all six deferrals on the wire (protocol 5, `openidea-server --web --project .`)
corrected two of them and confirmed three:

- **Ports** (`remote.ports`): was the one deferral that needed a design, not just a command. The
  desktop forwards a remote port to `127.0.0.1:<port>` on _this_ machine, from an SSH, container,
  iroh or WSL tunnel held in its `AppState`. A served client sits on the other side of that
  connection, so it can neither open the tunnel nor reach the server's loopback. The answer is the
  web server as the publishing mechanism, which is now built:
  - `crates/ide-host/src/ops/ports.rs` provides `ports_forwarded`, `ports_forward` and
    `ports_stop`. Tunnels live in a `PortForwards` registry on `Host`, keyed by
    `(SSH configuration, remote port)`, so asking twice returns the first tunnel instead of opening
    a second one.
  - `crates/ide-host/src/web_server/mod.rs` serves `GET`/`POST /api/port/<remote_port>/<rest>`:
    it finds the tunnel, forwards the method, path and query, strips `host`, `connection`,
    `upgrade` and `cookie` (the session cookie authenticates against this server, never against
    the forwarded service), strips the `token` query parameter, and streams the body in both
    directions. Unknown port: 404. Unreachable upstream: 502. It sits behind the same auth gate as
    `/api/ws`, so a forwarded port is not exposed to an unauthenticated caller.
    The client opens `http://<server>/api/port/<remote_port>/` and the server does the rest. Five
    tests cover it, including that the session cookie does not leak.

- **Profiler**: was blocked, now served. The desktop's three commands were
  `#[desktop_command]` because they read `AppState` and a Tauri window; everything they need is
  on `Host`, so `crates/ide-host/src/ops/profiler.rs` now provides `profiler_prepare`,
  `profiler_collect` and `profiler_gc_before_stop`. `.NET` CPU profiling stays refused on the
  server: the desktop path rewrites the launch with the built program and the IDE-installed
  dotnet-trace, and a `.NET` launch we cannot resolve would profile the wrong process.
- **GitHub Issues** and **GitHub Actions**: my earlier note was wrong. The commands are named
  `gh_*`, not `github_*`, and `ide-host`'s `github` domain registers
  `gh_api`, `gh_availability`, `gh_account_repos`, `gh_pr_checkout`, `gh_pr_list` and
  `gh_pr_prepare_diff`. Live, in a project window: `gh_availability` returns
  `kind: ready, login: alecuba16, repo: l0ng-ai/openidea`, and `gh_api` rejects a malformed
  request with `argument request: missing field endpoint`, which only a registered handler can
  say. The reference reaches everything else (`issues`, `actions/runs`, `actions/runs/{id}/jobs`,
  job logs, re-runs) through `gh_api`, so both windows are portable. **Wrongly deferred; porting.**
- **Notifications**: no notification command and no notification event on the wire, but the window
  never needed one: the reference fills it from `notificationStore`, in-process frontend state.
  nsh already has the same thing in `src/platform/notifications.tsx` (a signal, `notify`,
  `dismiss`, `NotificationStack`). Porting it from that store, with no invented backend.
  **Portable; porting.**
- **Logcat**: was blocked, now served. `crates/ide-host/src/ops/android.rs` provides
  `android_devices` and a streaming `android_logcat` (cancelled through `begin_request`, where the
  desktop used `AppState`), and the web dispatcher's always-empty `android_devices` stub is gone so
  the real answer reaches a client. On a machine without `adb` the honest answer is `unavailable`
  with the install hint, which the panel shows.

Everything the UI could reach is now ported. Profiler and Logcat needed their commands moved from
`src-tauri` into `ide-host`; Ports needed a publishing mechanism a browser client can reach, which is
the web server's `/api/port/<n>/...` proxy. All three are done, nothing here is deferred any more,
and nothing was invented to look complete.

### Phase 4 - rich surfaces

Markdown on `TextView`, math on its built-in math, rich editor on `RichEditor`, plots on the plot
components, profiler flame graph on `Canvas`, ER diagram on `Canvas`, notebook, agents transcript.
Web-dependent content (plugin views, MDX, DevTools) via `<WebView>`.
Exit: feature parity list in the inventory with an owner per row.

### Phase 5 - mobile

`Idiom::Phone` layout: tab shell, sheets for dialogs, touch targets, safe areas, the phone pairing
flow the repo already has. Same screens, different composition.
Exit: `nsh run --target ios` on the phone client.

## Risks

- **Editor depth**: CM6 carries 135 files of custom extensions (inlays, lanes, sticky scroll,
  merge panes, vim). nsh's editor is capable but not identical; some features need new primitives
  in nsh itself (upstream, by its own rules), some are deferrable.
- **Divergence with the GPUI worktree**: `ide-gpui-shell` already encodes these screens in Rust.
  Decide per screen whether the nsh TSX version replaces it or the Rust one is reused through
  `nshm`. Decision needed before Phase 2.
- **Web bundle weight**: nsh's web runtime is ~3.4 MB Brotli before app code, against the current
  ~39 MB `dist`, so it is not a regression, but it is a new dependency to trust.
- **nsh maturity**: 0.10.1, daily nightlies, breaking changes documented per release. Pin a version
  and follow `nsh.dev/releases/upgrade`.
- **macOS only at first**: Windows/Linux backends exist but are unverified by this plan.

## Open decisions

1. Where the nsh app lives: `nsh/` subdirectory of this repo (one repo, one backend) vs separate
   repo. Recommend in-repo.
2. TSX-first vs Rust-first for screens: TSX for screens, Rust (`nshm`) for hot paths.
   Recommend TSX-first.
3. Relationship to `ide-gpui-shell`: replace screen by screen, or keep both targets.
   Needs a maintainer call.
