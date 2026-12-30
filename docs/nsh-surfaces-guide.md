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

## States, and what each one claims

| State       | What it means                                                             |
| ----------- | ------------------------------------------------------------------------- |
| `verified`  | Observed in the running app, or against a reference capture of that view. |
| `partial`   | Part of it is observed, the rest is still unknown.                        |
| `divergent` | It differs from the reference, and the note says how.                     |
| `source`    | Read from the code only. The note says which file, and nobody ran it.     |
| `not-run`   | Nobody looked, or it could not be run.                                    |

`verified` is reserved for something that was actually seen at runtime or in a reference capture.
A fact read out of the source is `source`, and the note carries the file it came from, so a later
pass knows it still has to be confirmed against the app. `scripts/nsh-surfaces.test.ts` enforces
both: a `source` cell that does not name a file, or any cell without a note, fails the suite.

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

One agent alone:

1. `pnpm surfaces:next` to pick the top row.
2. Measure it: open the surface in the running app (the probe server recipe in the skill), or read
   the reference capture for the same view.
3. Record what you saw in the row, with the state and the number. "draws 3 rows, no sort control"
   beats "partial".
4. `pnpm surfaces` to re-render, `pnpm surfaces:check` to confirm the tree still matches.
5. One commit per batch of rows, with the measurement in the message when it changes a verdict.

## A swarm working on the same file

Several agents never write the central file at once. A worker takes rows, measures them and writes a
fragment; the coordinator folds the fragments in. The ledger and the fragments are what keep two
workers off the same row.

```bash
pnpm surfaces:next                  # the coordinator reads what is left
pnpm trackers:claim <worker> 3      # the worker takes the next 3 free rows
pnpm trackers:claim <worker> dialog:cloneDialog panel:notebook   # or the coordinator names them
pnpm trackers:claims                # who holds what; reports a row held twice
# the worker measures and writes docs/nsh-surfaces-fragments/<worker>.json:
#   [{ "row": "panel:git", "axes": { "view": { "state": "verified", "note": "..." } } }]
pnpm trackers:validate <fragment>   # the worker checks its own file before handing it over
pnpm trackers:merge                 # the coordinator folds every fragment in and renders
```

Rules that make the parallel run safe:

- A worker only touches its own fragment file and only its claimed rows; it never edits
  `docs/nsh-surfaces.json` or `docs/nsh-surfaces.md`.
- `--claim` takes the next free rows, so two workers started at once never overlap.
- `--merge` refuses an unknown row, an unknown axis and a malformed cell, exits non-zero and writes
  nothing, so a bad fragment cannot corrupt the state.
- The ledger and the fragment directory are working files, not committed state.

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
