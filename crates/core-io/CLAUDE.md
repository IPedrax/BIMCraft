# bimcraft-core-io

File helpers split out of `bimcraft-core` (the plan and the remaining steps are in
[docs/build-features.md](../../docs/build-features.md)). `bimcraft-core` re-exports every module.

## Modules

- `files`: the extensions of BIMCraft's files (`.bimc`, `.bimb`, `.bimt`, `.bimf`, …).
- `xlsx`: a one-sheet workbook, read and written.
- `odt`: ODT templates, filling and publishing a document set (feature `odt`).

## Rules

- This crate knows nothing of `Session` or commands.
- `ods` and `bcf` stay in `bimcraft-core` for now: `ods` builds a catalogue from the model and
  `bcf` runs in a `Session`. Moving the rest of the file formats here is `ТЗ-059.2`.
