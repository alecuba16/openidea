# OpenIDEA on Native Shell (nsh)

One OpenIDEA UI, written once. It replaces both current frontends: the React UI
inside the Tauri window and the UI `openidea-server --web` serves. It renders
natively on macOS, and the same source packages to a static site the server
serves to a browser or a phone.

The backend does not change. All of it stays Rust: `openidea-server` and the
`ide-*` crates behind it (LSP, DAP, terminals, git, plugins), spoken to over the
existing `api/ws` protocol. The port moves the UI off the webview, not the code
intelligence off the crates. The Tauri app is untouched while this is proven, so
both can run side by side.

## The three ways to run it

| What you get                     | Built with                                                                       | Needs                               |
| -------------------------------- | -------------------------------------------------------------------------------- | ----------------------------------- |
| Browser, phone, remote client    | `nsh package --target web`, served by `openidea-server --web --web-dir <bundle>` | a server running                    |
| Native window, backend elsewhere | `nsh package --target macos` (or `windows`, `linux`, `gpui`)                     | a server reachable over the network |
| Native window, self-contained    | the same `.app` plus an `openidea-server` beside it, started by the app          | nothing else                        |

The third one is the shape `pnpm dogfood:local` already ships for the Tauri app:
one folder with the app and the server binary. `nsh.json` `assets` ships the
binary and a stub web directory inside the `.app`, and the app starts the
server itself on launch (`src/platform/boot.ts`). Linking the server crates
into the nsh Rust app is the alternative; both are written up in
`../docs/plan-nsh-port.md`, and neither is needed for the first two.

## Layout

- `App.tsx` - boot: connect, take the launch project, install the menu.
- `src/platform/ipc.ts` - the wire protocol over nsh's native `WebSocket`.
- `src/platform/actions.ts` - the action registry menus and panels name.
- `src/workbench/` - shell: title bar, stripes, docking sizes, status bar, menu.
- `src/editor/EditorArea.tsx` - nsh's native `Editor` over the backend document.
- `src/panels/<id>.tsx` - one tool window each; `src/panels/types.ts` is the contract.
- `scripts/gen-theme.mjs` - generates `openidea-theme.json` from `src/styles/tokens.css`.

## Run

```sh
pnpm build                                   # the backend serves this dist/
cargo build -p ide-host --bin openidea-server
./target/debug/openidea-server --web --port 8931 --web-dir ./dist --project .

cd nsh
OPENIDEA_TOKEN=<token from the server output> nsh run . --target macos
```

`OPENIDEA_SERVER` overrides the address. The same app runs on the web target with
`nsh package --target web`, and its tests run headless with `nsh test`.

### Driving the app without taking the keyboard

`nsh run --headless` runs the app with no window on screen at all, so the machine
stays with whoever is using it, and `nsh test --attach` drives that session as it
is, in the window it would have shown. Both of the app's introspection APIs work
over it: `app.layout`, `app.viewStyle`, `app.shows`, `app.accessibility`, and the
same `press`/`type`/`scroll` steps a test uses.

```sh
# a development build ships no assets, so name the server it talks to
./target/debug/openidea-server --web --port 8990 --project ../fixtures/rust-app

cd nsh
OPENIDEA_SERVER=http://127.0.0.1:8990 OPENIDEA_TOKEN=<printed token> \
  nsh run --headless App.tsx

# from another shell: steps on stdin, each line a step
printf 'await app.press("label:More Tool Windows")\nconsole.log(JSON.stringify(app.layout("id:stripe-left")))\n' \
  | nsh test --attach
```

A step that cannot be taken prints the app's on-screen text, which is the quickest
way to see what a panel actually drew. Two notes on the headless host: no window
is created, so `Window.open` throws and the app takes its fallback path (Settings
opens its in-page dialog), and the desktop-only `--background` flag does the same
job with a real window when the window itself has to be checked.

The GPUI target (`nsh run --target gpui`) has no inspector of its own, and the
nsh binary carries no devtools for the TSX side, so this attach loop is the
debugging loop: nothing here reads the code to guess what was drawn.

## The self-contained app

One `.app`, no server to start: the bundle ships `openidea-server` and the app
spawns it on launch, on an ephemeral port with its own token. The last recent
project reopens, as the desktop app does, and quitting the app stops the server.

```sh
cargo build --release -p ide-host --bin openidea-server
node nsh/scripts/stage-server.mjs          # copies the binary into nsh/worker/
cd nsh && nsh package --target macos --sign "CodeSign"
```

Sign with a real identity, not `--sign -` (ad hoc): macOS keys a privacy grant to the bundle's
designated requirement, which an ad hoc signature makes the binary's cdhash, so every rebuild
looks like a different app and the Documents permission is asked again. With an identity the
requirement is `identifier "dev.openidea.nsh" and certificate leaf = H"…"`, the same on every
build, and the grant survives. Check with `codesign -d -r - <app>`; both builds must print the
same line. A machine with no such identity (`security find-identity -v -p codesigning` empty)
falls back to `--sign -` and pays the prompt again on each rebuild.

`worker/dist/index.html` is a stub: the server refuses to start without a web
directory, and the native window loads nothing from it. A server named through
`OPENIDEA_SERVER` or `host.params` is left alone, so the packaged app also
drives a backend somewhere else.

## Status

WIP, on `feat/nsh-shell`. Ported so far: workbench frame, application menu,
notifications, native editor over `doc_open`/`doc_edit`/`doc_save`, compact
layout, and all 45 tool windows, each checked against its
`src/features/<x>/` reference and driven against a real server:

Project, Problems, Terminal, Git, Find, TODO (project and current-file scopes),
Agents, Find Usages, Structure, Bookmarks, Run, Build, Pull Requests, Coverage,
Database, Compare, Hierarchy, Inspect Code, Notebook, Documentation, Endpoints,
Duplicates, Plots, Debug, Commit, Services, Database Output, Maven, Gradle,
sbt, Unity Project, Unit Tests, Remote Host, Python Console, Python Packages,
Jupyter Variables, Flutter Widget Preview, Flutter Property Editor, GitHub Issues,
GitHub Actions, Notifications, Ports, Profiler, Logcat.

No catalogue entry is left unported. Three windows needed backend work first, and it
is in: the profiler and device-log commands moved from `src-tauri` into `ide-host`,
and a remote port is forwarded for a browser client through the web server's
`/api/port/<n>/...` proxy. Two earlier notes were simply wrong and are recorded in
`docs/plan-nsh-port.md`: the GitHub commands are named `gh_*`, not `github_*`, and
the Notifications window is filled from an in-process store rather than the backend.

Both targets are checked against a real `openidea-server`, not mocks: the web
bundle served on port 8940 (project tree, `Cargo.toml` in the editor, Terminal
with a live PTY, one WebSocket) and the native window on `--target macos`.

Every panel shares one connection (`platform/ipc.ts`'s `invokeStream` for
`Channel<T>` commands); a panel never opens its own socket, because the server
seals a window to its first connection.

## Why the linter skips this directory

`nsh/` is not React. A component runs once and state lives in signals; mutable
locals and ref callbacks are the documented pattern, so the React rules
(`react/immutability`, hook rules) do not apply. It has its own type check
(`nsh check`) and its own tests (`nsh test`), which CI can run on their own.
