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
one folder with the app and the server binary. nsh has no sidecar slot for a
second binary inside a packaged `.app`, so the server lives beside it in that
folder and the app starts it through the `process` capability this app already
declares. Linking the server crates into the nsh Rust app is the alternative;
both are written up in `../docs/plan-nsh-port.md`, and neither is needed for the
first two.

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

## Status

WIP, on `feat/nsh-shell`. Ported so far: workbench frame, application menu,
notifications, native editor over `doc_open`/`doc_edit`/`doc_save`, compact
layout, and 42 of the 45 tool windows, each checked against its
`src/features/<x>/` reference and driven against a real server:

Project, Problems, Terminal, Git, Find, TODO (project and current-file scopes),
Agents, Find Usages, Structure, Bookmarks, Run, Build, Pull Requests, Coverage,
Database, Compare, Hierarchy, Inspect Code, Notebook, Documentation, Endpoints,
Duplicates, Plots, Debug, Commit, Services, Database Output, Maven, Gradle,
sbt, Unity Project, Unit Tests, Remote Host, Python Console, Python Packages,
Jupyter Variables, Flutter Widget Preview, Flutter Property Editor, GitHub Issues,
GitHub Actions, Notifications.

A window that is not ported says so; it does not draw an empty shell that looks
finished. Three of the 45 have no server-side support and are deferred with evidence in
`docs/plan-nsh-port.md`: Ports (the forwarding commands are desktop-only),
Profiler (its prepare/collect commands are desktop-only and no `ide-host` command
reaches `ide_profiler`) and Logcat (`android_devices` is an always-empty stub and
`android_logcat` is desktop-only). GitHub Issues, GitHub Actions and Notifications
were wrongly deferred first: the GitHub commands are named `gh_*`, not `github_*`,
and the Notifications window is filled from an in-process store rather than the
backend, so all three are ported.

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
