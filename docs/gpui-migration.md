# GPUI migration

Status: draft architecture for the `ts-to-gpui` branch. Goal: replace the
TypeScript/React/Tauri frontend with a Rust GPUI frontend that talks to the
existing backend (`crates/ide-*`, `ide-host`) in-process. The Tauri app stays
untouched and shippable on `main` until parity cutover.

Inputs: frontend inventory and backend surface research (2026-12-04), GPUI
pattern cookbook (scratch reports).

## Dependency decision

`gpui-kit = "0.12.0"` (crates.io, longbridge/gpui-kit, Apache-2.0, active
2026-12) is the UI dependency. It pins Zed's GPUI through the versioned
`gpui-pre 0.3.15` snapshot crates on crates.io, so there is no zed git
dependency and builds stay reproducible; it re-exports the real gpui API
(`div`, `WindowOptions`, entities, keymap) plus 60+ IDE widgets (dock, tab
bar, popup menu, input, list, notification) used for chrome. Compile-
verified on this machine (macOS aarch64, cargo 1.100): hello app builds
clean and opens a window. IDE-specific views (text editor, gutter) use raw
gpui primitives only, so a kit widget can be swapped for a custom one
without touching feature code. Zed's monorepo stays a read-only pattern
reference; its editor crate is not reusable.

## Non-negotiables carried over

- IPC coordinates stay the contract even in-process: 0-based lines, UTF-16
  columns/offsets (`ide-core/src/text.rs`). The GPUI editor adopts
  `ide_text::Document` as its buffer, so conversions happen in `ide-text`
  where they already live.
- Every backend call still flows through `ide_host::ops` fns; no feature
  reaches into another crate's internals. `IdeResult<T>` conversion at the edge.
- Backend -> UI notifications stay `IdeEvent` through an `EventSink`
  implementation, with the same coalescing semantics as `coalescing_sink`
  (`src-tauri/src/events.rs`) so UI code keeps its dedup assumptions.
- Cancellable work stays UI-allocated `RequestId` + `cancel_request`;
  streaming stays a `Channel<T>`-shaped abstraction. Both get Rust-native
  impls behind one trait so local and remote dev share the binding layer.
- User-visible text goes through the same catalog keys (`tx()` equivalent);
  the JSON files in `src/platform/locales/text/` are reused byte-for-byte.
- The visual system is the existing one: `src/styles/tokens.css` remains the
  source of truth; the GPUI theme module ports its values (Islands Light
  default, Islands Dark, dark-hc).

## Target architecture

```
crates/ide-gpui/           the GPUI frontend (new)
  src/bin/openidea-gpui/   entry: tokio runtime + gpui::Application bootstrap
  src/platform/            ipc bindings, actions, keymap, context, i18n, theme
  src/workbench/           shell, contributions registry, services
  src/ui/                  GPUI equivalents of src/ui primitives
  src/features/<name>/     one module per feature, register() like activate()
```

Backend reuse (no changes needed for the core path):

- `Host` / `Project` are plain Rust (`Arc`), re-exported from `ide-host`
  (`src-tauri/src/state.rs:7` already proves it). The GPUI app holds them
  directly and calls `ide_host::ops` fns.
- `Host::new` needs a Tokio runtime handle. The GPUI entry point creates the
  Tokio runtime first, leaks it (dropping a multi-thread runtime blocks on its
  pool, which the main thread must never do) and stores the built `Host` in a
  GPUI global; GPUI owns the UI thread.
  GPUI's executor is used for UI async; backend work stays on Tokio, bridged
  with `spawn_blocking`-style handoffs exactly like Tauri does today.
- Window identity: every op takes `window: &str`. GPUI windows register stable
  labels ("main", "aux-<n>") in a global registry; the label is what reaches
  the backend, so project-per-window keying keeps working.

### Frontend platform layer

| TS (`src/platform/`) | Rust (`crates/ide-gpui/src/platform/`) |
|---|---|
| `ipc.ts` `call` | `Ipc::call` -> direct `ide_host::ops` invocation behind a `CommandClient` trait |
| `onIdeEvent` | subscription registry fed by the GPUI `EventSink` |
| `nextRequestId` | same atomic counter + cancel registry |
| `actions.ts` registry | `ActionRegistry` global entity: id, title, category, `when`, keymap, `run(ctx)` |
| `context.ts` 132 context keys | `ContextKeys` map + when-clause evaluator (same expression grammar) |
| `keymap.ts` + 8 presets | same binding syntax parser (`Meta+Shift+O`, chords, mouse), presets loaded from keymaps dir; dispatch bridges to the registry |
| `i18n.ts` | serde over the existing JSON catalogs; `tx(key, params)` |
| themes | tokens ported into a theme module; `data-theme` variants become theme enum values |

`CommandClient` has two implementations: `InProcess` (calls ops fns) and
`Remote` (`ide_jsonrpc::Peer` against `openidea-server`). This is the frozen
contract: command names, argument names, payloads and events are identical to
today's IPC surface, so the JSON-RPC server keeps serving web/remote clients
unchanged.

### Workbench and contributions

`src/workbench/contributions.ts` (~45 extension points) becomes a typed
registry in Rust: each extension point is a `Global` slot holding
`Vec<Box<dyn Trait>>` or slot maps (tool windows, status items, overlays,
editor kinds, run executors, settings pages, ...). Features register through
the same slots in `register()` functions, called from a static feature list
(the `src/features/index.ts` equivalent). Cross-feature communication keeps
going through contributions and services, never feature-to-feature imports.

### Editor

The editor is the migration's long pole (CodeMirror 6, ~71.5k LOC TS).
Strategy: build a native GPUI text view on `ide_text::Document`:

1. Read-only rendering: text layout, fonts, gutter, selection highlight.
2. Edit loop: local `ChangeSet` application (responsive typing), document
   sync to `Documents` in-process, `DocPatched`/diagnostics as subscriptions.
3. Syntax highlighting through `ide-syntax` (tree-sitter) with the same
   token classes as the current theme.
4. LSP surfaces on top: completion popup, hover, signature help, find bar,
   folding, breadcrumbs, multi-cursor, sticky scroll, rainbow brackets.

Each step ships behind the editor-kind contribution so the rest of the
workbench is testable without a finished editor. Webview CM6 is rejected as
a permanent solution: it would keep a browser engine in the dependency tree
and split input/IME handling; it stays available as a milestone fallback only
if step 1-2 proves unworkable.

### Desktop shell services

The ~190 `#[desktop_command]` fns in `src-tauri` get a new home in
`crates/ide-gpui` (window management, file dialogs, clipboard, notifications,
hotkeys, ssh askpass, remote-dev client). They move as they are needed by
ported features, not in one bulk port.

## Migration waves

Each wave lands green (`cargo build` + clippy + tests + `pnpm` checks
untouched for the TS app) and is reviewed by a fresh-context reviewer before
the next starts.

| Wave | Content | Exit criteria |
|---|---|---|
| 0 | GPUI dep decision + hello window in workspace (this branch) | window opens from `cargo run -p ide-gpui`; TS checks untouched |
| 1 | platform layer: theme (tokens), i18n (catalogs load), actions registry + when-clauses, keymap parser + presets, CommandClient in-process, EventSink | unit tests for each; sample action bound to a keybinding runs |
| 2 | workbench skeleton: window shell, status bar, tool-window stripes, overlay host; ui primitives (Button, Input, List, Tree, Tabs, Menu, Popup, Dialog, Splitter) | app boots to an empty workbench in Islands Light + Dark screenshots |
| 3 | tiny + medium features that don't need the editor (project-trust, todo, scratch, welcome, run-anything, ...) | feature parity checklist per ported feature |
| 4 | editor core (steps 1-2 above), project-tree, search, problems | opens a file, edits, saves, diagnostics visible |
| 5 | editor LSP surfaces + remaining core workflow (terminal via PTY rendering, vcs) | parity checklist for editor + vcs basics |
| 6 | heavy features (run, debugger, settings, agents, database, github, ...) in size order | per-feature parity checklists |
| 7 | cutover review: default frontend switch, remove web-only code paths that GPUI cannot serve (webBridge decision), remote-dev verification against `openidea-server` | maintainer sign-off |

Web target (`webBridge`, browser mode): GPUI is desktop-only. Dropping the
web target is a maintainer decision recorded for wave 7, not assumed here.

## Testing and evidence

- Ported features carry their vitest behavioral specs as Rust integration
  tests (the TS specs are the checklists).
- Backend harnesses keep running unchanged: `language_smoke`, `pnpm smoke`,
  `pnpm eval` exercise `ide-host`, which this migration does not modify.
- UI evidence per wave: screenshots in Islands Light + Dark at default and
  narrow sizes, keyboard walkthroughs; review cycles use fresh-context
  reviewers with numbered findings.

## Risks / decision points

1. Editor surface (largest single risk) - native GPUI text view plan above;
   milestone fallback = temporary webview, to be revisited at wave 4 exit.
2. Tokio + GPUI executor cohabitation - bounded by the single Handle global
   and `spawn_blocking` bridges; spike in wave 0.
3. Event coalescing semantics must match `coalescing_sink` or UI code thrashes.
4. Keymap parity: physical-key handling, chords, mouse bindings, 8 presets.
5. `PluginHost` construction is Tauri-coupled (`src-tauri/src/commands/plugin.rs`);
   needs a GPUI constructor path in wave 6.
6. Scale: ~640k LOC TS frontend; wave slicing keeps every intermediate state
   shippable; big five features (vcs/run/agents/settings/database) are last.