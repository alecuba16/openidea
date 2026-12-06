# GPUI migration

Status: active plan for the merged `gpui-port` branch. Goal: replace the
TypeScript/React/Tauri frontend with a Rust GPUI frontend that talks to the
existing backend (`crates/ide-*`, `ide-host`) in-process, at 1-1 parity with
the current TypeScript UI: pixel-comparable screenshots at the same states
and window sizes (Islands Light + Islands Dark), the same actions with the
same ids and shortcuts, and the same user-visible strings (both locales).
A wave is not done until its surfaces are indistinguishable from the
TypeScript IDE to a reviewer comparing them side by side. The Tauri app stays
untouched and shippable on `main` until parity cutover.

History: two tracks were developed independently from main (70f6316).
`ts-to-gpui` built the platform layer wave by wave; `gpui-port` grew a
feature-first spike (`crates/ide-gpui-shell`, see `docs/gpui-port/ADR-001.md`).
Merge commit 60bd6a5 brings the platform layer into this branch; the
`ts-to-gpui` worktree is retired after this. The waves below are therefore
no longer greenfield ports: waves 2-4 are retrofits of the existing
`ide-gpui-shell` (editor, find, goto, hover, completion, diff, terminal, vcs,
settings, search-everywhere, structure, tree, tabs, history, run, problems,
gutter, workbench chrome) onto the `ide-gpui` platform layer; waves 5-7 finish
what the shell does not have.

Inputs: frontend inventory and backend surface research (2026-12-04), GPUI
pattern cookbook, branch-combine analysis (scratch, 2026-12-04).

## Dependency decision

`gpui-kit = "0.12"` (crates.io, longbridge/gpui-kit, Apache-2.0, active
2026-12) is the UI dependency; the workspace dep enables `syntect` (used by
the shell), the shell crate also enables `test-support`. It pins Zed's GPUI
through the versioned `gpui-pre 0.3.15` snapshot crates on crates.io, so there
is no zed git dependency and builds stay reproducible; it re-exports the real
gpui API (`div`, `WindowOptions`, entities, keymap) plus 60+ IDE widgets (dock,
tab bar, popup menu, input, list, notification) used for chrome. IDE-specific
views (text editor, gutter) use raw gpui primitives only, so a kit widget can
be swapped for a custom one without touching feature code. Zed's monorepo
stays a read-only pattern reference; its editor crate is not reusable.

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
crates/ide-gpui/           the platform layer (landed, wave 1)
  src/platform/            ipc bindings, actions, keymap, context, i18n, theme
crates/ide-gpui-shell/     the feature shell (exists, being retrofitted)
  src/main.rs              entry: tokio runtime + gpui::Application bootstrap
  src/editor/ diff/ terminal/ vcs/ settings/ search_everywhere/ structure/
  tree/ tabs history/ run/ problems/ gutter workbench/ uitest/
```

The long-term shape stays as originally planned: the shell's feature modules
migrate under `ide-gpui` (or sibling feature crates) once the retrofit is
done; `ide-gpui-shell` shrinks to the entry binary and uitest harness. Which
feature modules promote to their own crates is decided per wave, not up front.

Backend reuse (no changes needed for the core path):

- `Host` / `Project` are plain Rust (`Arc`), re-exported from `ide-host`
  (`src-tauri/src/state.rs:7` already proves it). The GPUI app holds them
  directly and calls `ide_host::ops` fns.
- `Host::new` needs a Tokio runtime handle. The combined entry point owns the
  runtime on a dedicated thread and keeps its `Handle` plus a `Notify` stop
  (the shell's `host/mod.rs` pattern, `ADR-001` D1 caveat): the render thread
  never enters blocking code and shutdown is explicit instead of leaking the
  runtime. GPUI's executor is used for UI async; backend work stays on Tokio,
  bridged with `spawn_blocking`-style handoffs exactly like Tauri does today.
- Window identity: every op takes `window: &str`. GPUI windows register stable
  labels in the platform window registry; the label is what reaches the
  backend, so project-per-window keying keeps working.

### Frontend platform layer (landed in merge 60bd6a5)

| TS (`src/platform/`)          | Rust (`crates/ide-gpui/src/platform/`)                                                                                  |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `ipc.ts` `call`               | `Ipc::call` -> direct `ide_host::ops` invocation behind a `CommandClient` trait; `IdeHost` GPUI global                  |
| `onIdeEvent`                  | `EventBus` subscription registry (per-window, per-tag) fed by the GPUI `EventSink`                                      |
| `nextRequestId`               | same atomic counter + cancel registry                                                                                   |
| `actions.ts` registry         | `ActionRegistry`: dotted stable id, title, category, `when`, keymap, `run(ctx)`                                         |
| `context.ts` 132 context keys | `ContextKeys` map + when-clause evaluator (same expression grammar)                                                     |
| `keymap.ts` + 8 presets       | same binding syntax parser, 8 presets embedded from `keymaps/presets.json` (generated by `scripts/gen-gpui-keymaps.ts`) |
| `i18n.ts`                     | serde over the existing JSON catalogs; `tx(key, params)`                                                                |
| themes                        | `theme.rs`: 612 pinned token values x 3 themes, tests assert against `tokens.css`                                       |

`CommandClient` has two implementations: `InProcess` (calls ops fns) and
`Remote` (`ide_jsonrpc::Peer` against `openidea-server`). This is the frozen
contract: command names, argument names, payloads and events are identical to
today's IPC surface, so the JSON-RPC server keeps serving web/remote clients
unchanged.

### Workbench and contributions

`src/workbench/contributions.ts` (~45 extension points) becomes a typed
registry in Rust: each extension point is a `Global` slot holding
`Vec<Box<dyn Trait>>` or slot maps. The shell's existing workbench chrome
(titlebar, statusbar, stripes) moves under it during the wave 2-3 retrofit.
Features register through the same slots in `register()` functions;
cross-feature communication keeps going through contributions and services,
never feature-to-feature imports.

### Editor

The editor is the migration's long pole. The shell already has a working
spike (`ide-gpui-shell/src/editor/`, ~1600 LOC mod plus find strip, goto,
hover, completion) built on raw gpui primitives. Strategy unchanged:

1. Read-only rendering: text layout, fonts, gutter, selection highlight.
2. Edit loop: local `ChangeSet` application (responsive typing), document
   sync to `Documents` in-process, `DocPatched`/diagnostics as subscriptions.
3. Syntax highlighting through `ide-syntax` (tree-sitter) with the same
   token classes as the current theme.
4. LSP surfaces on top: completion popup, hover, signature help, find bar,
   folding, breadcrumbs, multi-cursor, sticky scroll, rainbow brackets.

The spike covers parts of steps 1, 2 and 4; wave 5 hardens it (IME,
multi-cursor, undo/redo depth, large files) rather than rebuilding it.
Webview CM6 stays rejected as a permanent solution.

### Desktop shell services

The ~190 `#[desktop_command]` fns in `src-tauri` get a new home in
`crates/ide-gpui` (window management, file dialogs, clipboard, notifications,
hotkeys, ssh askpass, remote-dev client). They move as they are needed by
retrofitted features, not in one bulk port.

## Migration waves

Waves 0-1 are done (this branch: platform layer landed via merge 60bd6a5,
shell spike landed on `gpui-port`). Waves 2-4 are retrofits: they do not port
features, they move already-working shell code onto the platform layer and
delete the shell's duplicate implementations. Waves 5-7 finish what the shell
does not have.

Each wave lands green and is reviewed by a fresh-context reviewer before the
next starts.

### Retrofit rules

- Every retrofit wave must keep `ide-gpui-shell`'s uitest suite green
  (`--uitest` scripts, `tests/overlay_focus.rs`) and pass the corresponding
  `ide-gpui` unit tests (theme/keymap/context/actions/i18n).
- The uitest key-dispatch path must survive the keymap retrofit: uitest
  scripts name keys like `esc`; the keymap layer must expose the same
  dispatch (`dispatch_keystroke`) surface.
- Deletions are part of the exit criteria: a retrofit wave is done when the
  shell's duplicate of the platform piece is gone, not when the platform
  piece is also used.
- Review cycles stay fresh-context with numbered findings.

### Wave table

| Wave | Content                                                                                                                                                                                                                                                                                                                                                                                | Exit criteria                                                                                                                                                                   |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | done: GPUI dep decision + hello window (both tracks)                                                                                                                                                                                                                                                                                                                                   | historical                                                                                                                                                                      |
| 1    | done: platform layer on `ide-gpui` (merge 60bd6a5) + shell spike with 12 features on `ide-gpui-shell`                                                                                                                                                                                                                                                                                  | historical; unit tests (71) + uitest green on the merged branch                                                                                                                 |
| 2    | theme + host/IPC consolidation: delete `ide-gpui-shell/src/theme/`, port `Density`, syntax palette and semantic accessors into `ide-gpui` theme.rs, rewrite shell call sites; delete `ide-gpui-shell/src/host/mod.rs`, shell uses `IdeHost` + `EventBus`, runtime owned by thread + `Notify` in the shell binary; single `openidea-gpui` bin (shell's; platform bin's setup folded in) | uitest green with zero theme/host duplicates; screenshots Islands Light + Dark unchanged from pre-retrofit (byte-comparable states); unit tests incl. new Density/syntax tokens |
| 3    | actions + keymap retrofit: shell `main.rs` key if-chains -> stable-id actions with when-clauses, bindings from `presets.json`; shell features register through `ActionRegistry`; find_strip context binding routed via keymap layer                                                                                                                                                    | keyboard walkthrough of every migrated binding; uitest drives bindings through keymap dispatch; actions have the same ids/shortcuts as the React IDE                            |
| 4    | i18n retrofit: wrap all shell user-visible strings with `tx()` lookups, add new keys to `en.json` + `zh.json`; then contributions/workbench consolidation: shell workbench chrome under `ide-gpui` workbench module                                                                                                                                                                    | zero hardcoded user-visible strings in the shell; `textCatalog`/`i18n` tests pass; Light + Dark + narrow screenshots                                                            |
| 5    | editor core hardening (spike exists: editor mod, find, goto, hover, completion): IME, multi-cursor, undo/redo, large files, folding, breadcrumbs; plus what the shell lacks from tiny/medium features (project-trust, todo, scratch, welcome, run-anything)                                                                                                                            | opens a file, edits, saves, diagnostics visible; per-feature parity checklist; keyboard walkthrough; uitest coverage                                                            |
| 6    | LSP surfaces completion (signature help, sticky scroll, rainbow brackets) + heavy features the shell lacks, in size order (debugger, agents, database, github; run/vcs/settings/terminal already exist in the shell and get parity checklists)                                                                                                                                         | per-feature parity checklists                                                                                                                                                   |
| 7    | cutover review: default frontend switch, remove web-only code paths that GPUI cannot serve (webBridge decision), remote-dev verification against `openidea-server` via `CommandClient::Remote`                                                                                                                                                                                         | maintainer sign-off                                                                                                                                                             |

Wave-5 progress (branch `gpui`): breadcrumbs landed early (commit 68cbabca5,
see above). Multi-cursor landed: occurrence math ported from
`src/editor/core/cm/editing.ts` into `editor/multi_cursor.rs`, the kit's native
selection list carries the ranges (`add_selection`, per-range carets, edits
apply bottom-up), actions `code.addCaretNextOccurrence`,
`code.selectAllOccurrences`, `code.unselectOccurrence` ride the TS ids and
presets unchanged (commit 5b6872cb3). Large-file gating landed: `document.ts`
`bannerFor` semantics on `DocumentInfo.large/too_large` (backend thresholds
5 MiB / 50 MiB, `ide-vfs/encoding.rs`), non-syncing docs skip edit sync and the
LSP providers (commit a19b7cdf8). Run Anything landed: the palette from
`src/features/run-anything/` with model.ts's filtering/groups, `runAnything.show`
action, routing into RunPane configs and temporary shell commands, in-memory
history for now (commit 5b71cb6d2). Wave-5 hardening and small features
landed: IME and undo/redo pinned as contract tests (verified-existing vs
CM6, two vendor-only divergences documented in `editor/undo.rs` and risk
7 — commits 5dd40a645, c38388379), the too-large banner
(`editor/banner.rs`), project-trust prompt replacing boot auto-trust
(`project_trust/`, commit f709d994e), the TODO tool window
(`todo/mod.rs`, commit 21069b371) and scratch files with the language
chooser (`scratch/mod.rs`, commit 121814919). The keyboard-walkthrough
evidence round ran the todo/scratch/run-anything flows through `--uitest`
against the release binary and caught a real run-anything list panic
(fixed, commit 69f818fc3); uitest learned the `runAnything`,
`projectTrustDialog` and `scratchChooser` overlay names. Welcome slice 1
landed (`welcome/mod.rs`, commit f03700067): `--welcome` boots the
no-project welcome screen with the read-only recents list (search,
keyboard nav, empty states; `RecentProjects::load` over
`~/.openidea-gpui/config/recent.json`). The remaining welcome slices
landed (branch `agent/continue-porting-migrating-the-o`): open-through-trust

- record-on-open (1ad8cf22d), the Recent Projects popup (45b279bfd), the
  Customize page (149f7ab0a), keyboard fixes (c479a9ee5), and run-anything
  providers + reopen-last + folder picker (1cd70f8a3). Wave 5 is complete.

Wave-4 progress (branch `gpui`): action-title localization landed with TS-parity
semantics — `ActionRegistry` resolves source titles through `tx` at registration,
`retitle` overrides localize through the catalog (verbatim raw,
`actions.ts:103-135`), `relocalize` re-applies on locale change and keeps the
English title in `keywords` for search; the shell's `appearance.locale` settings
row switches the language at runtime (`SettingsWindowEvent::LocaleChanged` →
`set_locale` + `relocalize`). Commits 8c53aa153, 0186405c9, 82b77c9bd;
fresh-context review findings addressed. The workbench chrome move landed:
titlebar, stripes and statusbar live in `ide-gpui/src/workbench/`, the shell
keeps `pub use` re-exports (commit 6db66990f). The remaining hardwired strings
are gone: settings row labels/hints and page titles, Search-Everywhere
category tabs and headers, the VCS author placeholder and the agents accept
error all resolve through `tx`, with the 113 missing `en.json` keys added
(commit 18f1f8944; 75 keys still lack a zh translation, zh falls back to
English until a translator adds them). Editor breadcrumbs also landed early
from wave 5 (commit 68cbabca5): the strip paints the symbol chain at the caret
from `doc_outline`, port of `StatusItems.tsx` CodeBreadcrumbs. Remaining
wave-4 work: Light + Dark + narrow screenshots.

Web target (`webBridge`, browser mode): GPUI is desktop-only. Dropping the
web target is a maintainer decision recorded for wave 7, not assumed here.

Wave-6 progress (branch `agent/continue-porting-migrating-the-o`): the
editor surfaces landed first — signature-help pure halves
(`editor/signature.rs`), sticky-scroll settings re-read + rainbow refresh
(slice C), then the debugger core: S2 gutter interactions + breakpoint
conditions, S3 watches + variable editing, S4 frames walk + smart step +
run-to-cursor, S5 attach popup + config chooser, S6 exception filters +
function/data breakpoints. The heavy features followed the survey order:
agents S1-S5 (lifecycle actions + composer, interruption control + rollback

- branch checkout, MCP registry + skills + plugin marketplace + custom
  agents), database S1-S4 (catalog depth + DDL actions, results tabs +
  transaction controls, data editing in the table grid), github S2-S5 (issue
  search panel + timeline depth, PR create flow + changes tree), welcome 5-6.
  The queued wiring landed in one slice: agents interrupt-recovery rows
  (resume/resumeAll/dismiss/rollBackToMessage with the fork-reply turn fix),
  github create/checkout/selectOpened rows with the pane's create-tab mount,
  debug.attachToProcess/attachUnity rows, and the uitest `breakpointDialog`/
  `attachPopup` overlay names. The debugger's C6-C7 View Breakpoints
  dialog landed with its full wiring (dialog entity + shell overlay mount,
  17-event drain with drafts, line/special/class sync, `breakpointsDialog`
  uitest name) alongside database S8 (sql lexer/reformat/unsafe, ER diagram
  model), database S9 (console pane wiring + explain flow) and the database
  settings page. The agents tail landed after the doc's last status cut:
  automations editor depth and session schedules (S6, `agents/schedules.rs`)
  and session assets + external sessions/import + interrupt-recovery rows
  (S7, `agents/assets.rs`; the unread badge and HomeEditor port predate
  it). Remaining wave-6 slices:
  github S6
  (review-mode editor, sequenced with the vcs diff-editor), github S7
  (issues/gist, scope candidate); database S5/S6's desktop-only ops stay
  parked on risk 15, agents S8 aux windows on risk 16, debugger S7/S8 (JVM
  heap/memory, language-specific) on the survey's scope question.

## Testing and evidence

- `ide-gpui-shell`'s uitest harness is the integration layer: it drives the
  real window (`uitest/mod.rs`, `dispatch_keystroke`) and is extended with
  each retrofit wave.
- `ide-gpui` unit tests are the platform layer's contract (theme values vs
  `tokens.css`, keymap parser, when-clauses, i18n loading).
- Backend harnesses keep running unchanged: `language_smoke`, `pnpm smoke`,
  `pnpm eval` exercise `ide-host`, which this migration does not modify.
- UI evidence per wave: screenshots in Islands Light + Dark at default and
  narrow sizes, keyboard walkthroughs; review cycles use fresh-context
  reviewers with numbered findings.

## Risks / decision points

1. Editor surface (largest single risk) - spike exists but needs hardening;
   revisit the webview fallback question at wave 5 entry, not before.
2. Tokio + GPUI executor cohabitation - bounded by the single runtime-thread
   - `Handle` + `Notify` pattern adopted in wave 2.
3. Event coalescing semantics must match `coalescing_sink` or UI code thrashes;
   the shell's flat `BroadcastSink` is replaced by the platform `EventBus` in
   wave 2 - subscribers must be re-verified.
4. Keymap parity: physical-key handling, chords, mouse bindings, 8 presets -
   proven by the parser's unit tests, exercised end-to-end only at wave 3.
5. `PluginHost` construction is Tauri-coupled (`src-tauri/src/commands/plugin.rs`);
   needs a GPUI constructor path in wave 6.
6. Scale: the shell covers ~12 features already; remaining TS surface is the
   long tail. Wave slicing keeps every intermediate state shippable; big
   features not yet in the shell (debugger, agents, database, github) are last.
7. Undo grouping is vendor-blocked: gpui-base's `UndoManager` has no
   time-based group split (CM6 `newGroupDelay` 500 ms) and is `pub(crate)`,
   so no shell-side timer can split merged transactions. Documented in
   `editor/undo.rs`; the fix is a timestamp check in gpui-base's
   `push_batch`, filed upstream. TS `sharedHistory` is not a CM6 option
   here — it is the app's own slot/attachment routing flag
   (attachment.ts:56) and moves to the attachment-feature parity list.
8. Wave-6 parity decisions needed from a maintainer:
   - Rainbow-bracket default: Rust `rainbow_brackets` defaults to false
     (ide-core settings.rs), TS defaults on (DEFAULT_RAINBOW_OPTIONS,
     rainbowBrackets.ts:53). Matching TS flips a persisted default.
   - Per-language sticky-scroll exclusions need a list-type settings row
     the shell's settings model has no RowKind for — a new control
     pattern ("Show sticky lines for:", zh.json:3733 only). Deferred
     until the list row kind is decided.
   - Rainbow angle brackets (`<`/`>` kind) need per-language syntax-tree
     node data (TS reads `[rainbow-brackets]` node names from
     `languages/<id>.toml`); the shell is lexical-only so far. Scoped out
     of slice B pending that data.
9. Debugger wave-6 scope and kit API decisions needed from a maintainer:
   - Whether wave-6 targets core parity (slices S1-S6: actions/keymap,
     gutter interactions + conditions, watches, frames/run-to-cursor,
     attach/launch picker, exception/function/data breakpoints) or also
     the language-specific extras (S7/S8: JVM heap/memory/hotswap, JS
     devtools, Flutter DevTools, disassembly, stream trace) — each a
     project on its own.
   - Inline variable values while suspended need an editor widget the
     kit does not expose yet (TS valueTooltip/inline values); either a
     new kit API or a shell overlay pattern (the rainbow collection is
     the precedent).
10. Completion item commands (signature slice follow-up): the kit's
    `insert_completion` never runs item `command`s, so
    `editor.action.triggerParameterHints` (completion.ts:647) cannot fire
    after accepting a parameterized completion — needs a kit completion
    command hook or a shell-side runner (maintainer: kit API vs shell).
    `parameter_info_or_leave` is ported with tests but has no call-site
    until snippet completions insert `()`. The java debug smoke baseline
    needs Maven on PATH (brew install maven; CI installs it via apt) and
    `OPENIDEA_SERVER=$PWD/target/release/openidea-server` (the harness
    defaults to target/debug, smoke/server.ts:21).
11. Debug adapter error clarity: with no jdtls on PATH the java debug
    adapter falls back to `java-analyzer` and the start error names
    java-analyzer instead of the actually-missing jdtls
    (languages/java.toml:76-84 fallback; ide-host/ops/java.rs:957-969;
    ide-dap/adapter.rs:629). The smoke itself passes with the CI-pinned
    jdtls on PATH (JDTLS=1.63.0, language-smoke.yml:281-287); possible
    hint polish so the error points at the missing prerequisite
    (maintainer: copy question, not a parity gap).
12. Sticky overlay interactions are kit-blocked: vendored gpui-base's
    `EditorOverlayRow` carries only bounds/background/line, overlay rows
    paint under `paint_mouse_listeners`, and `EditorOverlayRenderer`
    exposes no click callback — click-to-scroll on sticky rows
    (stickyScroll.ts onMouseDown) and selection painting on overlay rows
    need a kit API extension (hit-test on row.bounds or an on_row_click
    field). Scroll follow landed shell-side via the per-frame
    first_visible_line signal; the interaction gaps are recorded, not
    guessed (maintainer: kit PR vs shell overlay pattern).
13. `sticky_lines_disabled_languages` is consumed by the shell's sticky
    config but has no settings-UI row: the settings pane's RowKind has
    no list-kind (multi-select language list), and the TS exposes it as
    a language picker. Needs a maintainer decision on the settings
    pane's widget scope (add a list row kind vs skip the row and leave
    it settings-file-only).
14. Completion-accept commands are kit-blocked: TS fires item
    `command`s on accept (completion.ts:624-647, e.g.
    `editor.action.triggerParameterHints`), but gpui-component 0.12's
    `CompletionMenu::select_item` (completion_menu.rs:286) →
    `insert_completion` never reads `item.command` and
    `CompletionProvider` has no accept callback. The pure decision half
    is ported (`completion::accept_command`), but firing it needs a kit
    API extension (on_completion_accept callback or a command read in
    insert_completion; maintainer: kit PR). Related: the snippet-accept
    path that `parameter_info_or_leave` hangs off does not exist in the
    shell yet, so that pane wiring waits with it.
15. Database export/tooling ops are desktop-only: 10 ops TS uses
    (dump/export/tooling/server_version/external-tunnel) exist only in
    `src-tauri/src/commands/db.rs:16-114`, not in `ide-host` — the GPUI
    shell cannot call them. Database slices S5/S6 (export/dump, external
    tunnel) are blocked on a port-or-scope ruling (port the ops into
    ide-host vs mark them out of GPUI-scope; maintainer).
16. No auxiliary-window pattern exists in the GPUI shell: TS docks
    agent tasks into separate OS windows (taskWindowRouting.ts,
    `auxiliaryWindow`) and `agent_set_recovery_window` semantics are
    window-label-based. Agents slice S8 (aux task windows) needs a
    GPUI multi-window design ruling before any port (maintainer); the
    pane-docked flows do not depend on it.
