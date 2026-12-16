# AGENTS.md

Instructions for coding agents that work in this repository.

## What this is

A desktop app to design 12-stitch punch cards for the Toyota KS858 knitting machine. The user
selects pattern holes on a grid. The app adds the fixed geometry (card outline, feed holes,
corner holes) and exports a DXF file for a cutting plotter.

- Rust (edition 2024), GUI with egui/eframe.
- Target: Debian Linux only. Fully offline, one executable.
- Units: millimetres everywhere.

## Commands

```sh
cargo build
cargo run
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

Before you say that a change is done: `cargo clippy --all-targets -- -D warnings` gives no
warnings and `cargo test` passes.

## Code map

| File | Contents |
|---|---|
| `src/geometry.rs` | Card dimensions, hole positions, outline. Single source of truth for all geometry. |
| `src/sheet.rs` | Sheet formats, maximum rows per sheet, row status. |
| `src/pattern.rs` | Pattern model and the plain-text pattern file format. |
| `src/history.rs` | Undo/redo. |
| `src/dxf_writer.rs` | ASCII DXF R12 export (hand-written, no DXF crate at runtime). |
| `src/settings.rs` | Settings, saved as TOML in `~/.config/knitting-punch-cards/`. |
| `src/canvas.rs` | Screen transform and hit testing for the card view. |
| `src/app.rs` | The eframe app: top bar, side panel, canvas, settings window. |
| `src/main.rs` | Starts the window. |

## Rules

- **One geometry, everywhere.** The screen and every export use `geometry.rs`. Never compute a
  hole position or the outline a second time in another module. A small error in the row
  pitch adds up over many rows, and the card does not feed in the machine.
- `geometry.rs`, `sheet.rs`, `pattern.rs`, `history.rs` and the writers must not depend on
  egui. Only `app.rs` and `canvas.rs` use egui.
- Card coordinates: x across the card (0 = left long edge), y along the card (0 = top end
  edge, y goes down). DXF coordinates have y up: the writer flips y.
- Export order: all holes first, outline last. A cutter that cuts in file order then cuts the
  outline last, and the card does not move while the holes are cut.
- Never delete pattern rows without a user action. If the rows do not fit on the sheet, show
  a warning and disable export.

## Tests

- Unit tests live next to the code (`#[cfg(test)] mod tests`).
- Tests run fully in-process: no network, no file system except temp files (`tempfile`).
- The `dxf` crate is a dev-dependency only. Tests use it to parse the DXF output.
- Write the test first, see it fail, then write the code.

## Git

- Commit messages: `<type>: <short description>` (`feat`, `fix`, `chore`, `docs`, …), as in
  `git log`.
- Do not commit `docs/superpowers/**` (design and plan documents). They stay untracked.
- Never create a git tag or a release. The maintainer does this.

## Language

Write docs, comments and UI text in simple, direct English (in the style of ASD-STE100):
short sentences, one instruction per sentence, no buzzwords.
