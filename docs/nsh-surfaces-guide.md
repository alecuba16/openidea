# The nsh surface tracker

Wave-by-wave parity numbers answer "how many ids". They do not answer "is this panel, this dialog, this
button right". The tracker is the file that answers that, one surface at a time.

- **State**: `docs/nsh-surfaces.json` (this is the file to edit).
- **View**: `docs/nsh-surfaces.md`, generated from the state, never edited by hand.

## The five axes

Every surface carries the same five, so two surfaces are always comparable:

| Axis       | Question it answers                                                               |
| ---------- | --------------------------------------------------------------------------------- |
| `function` | What it does, over which wire, or why it refuses.                                 |
| `style`    | Tokens, spacing, chrome, against `DESIGN.md`.                                     |
| `view`     | Which data it draws, and which it cannot.                                         |
| `position` | Where it sits, measured against the reference.                                    |
| `ui`       | The reference-vs-nsh comparison: `verified`, `partial`, `divergent` or `not-run`. |

A cell is a string or `{ "state": "...", "note": "..." }`. A surface with no recorded axis renders
as `not recorded`, which is the honest way to say "nobody looked yet".

## Kinds

| Kind        | What one row is                                                |
| ----------- | -------------------------------------------------------------- |
| `panel`     | one registered tool window panel (`nsh/src/panels`)            |
| `dialog`    | one modal or dialog module (`nsh/src/ui`)                      |
| `editor`    | one editor surface or ported id family                         |
| `workbench` | shell chrome: titlebar, statusbar, stripes, tool window header |
| `menu`      | one served menu family                                         |

## Commands

```bash
pnpm surfaces         # render docs/nsh-surfaces.md from the JSON state
pnpm surfaces:check   # fail when the tree has a panel or dialog the JSON does not list
pnpm surfaces:next    # list the rows that still have an axis to settle
pnpm surfaces:seed    # refresh the derived facts from the tree, keeping every judgement
```

`--check` fails when a new panel or dialog module appears that no row lists, so the tracker cannot
fall behind the tree. It never guesses a verdict: a row appears with its derived facts (source file,
tool window title, the header's own "ported from" and "not ported" sentences) and the rest stays
`not recorded`.

## Iterating over a row

1. `pnpm surfaces:next` to pick the top row.
2. Measure it: open the surface in the running app (the probe server recipe in the skill), or read
   the reference capture for the same view.
3. Record what you saw in the row, with the state and the number. "draws 3 rows, no sort control"
   beats "partial".
4. `pnpm surfaces` to re-render, `pnpm surfaces:check` to confirm the tree still matches.
5. One commit per batch of rows, with the measurement in the message when it changes a verdict.

Re-seeding keeps every hand-recorded axis, so `pnpm surfaces:seed` is safe to run whenever the tree
moves.

## Reference capture

```bash
./<built>/openidea-server --web --port 8787 --no-auth \
  --web-dir <ts-checkout>/dist --home ~/.openidea_rust --project <fixture>
REF_URL=http://127.0.0.1:8787/ node ~/.jcode/skills/openidea_builder/parity/ref-capture.mjs
```

Two things to check before trusting a number: `dist/` must be newer than the reference sources being
compared (`find src -newer dist/index.html -type f | wc -l`), and the reference's titlebar widgets sit
outside `[data-titlebar]`, so a titlebar probe needs `header[data-window-drag-region]`.
