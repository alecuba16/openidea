# OpenIDEA on Native Shell (nsh)

The same OpenIDEA UI, rendered natively on macOS and served to the web, over one
backend: `openidea-server`'s `api/ws` protocol. The Tauri app is untouched; this
is a second client of the same commands.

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

## Why the linter skips this directory

`nsh/` is not React. A component runs once and state lives in signals; mutable
locals and ref callbacks are the documented pattern, so the React rules
(`react/immutability`, hook rules) do not apply. It has its own type check
(`nsh check`) and its own tests (`nsh test`), which CI can run on their own.
