# AGENTS.md

Instructions for coding agents that work in this repository.

## What this is

A desktop app to design 12-stitch punch cards for the Toyota KS858 knitting machine. The user
selects pattern holes on a grid. The app adds the fixed geometry (card outline, feed holes,
corner holes) and exports a DXF file for a cutting plotter, or a 1:1 PDF to print and cut by
hand (with row numbers, file name, notes and a 100 mm test ruler).

- Rust (edition 2024), GUI with egui/eframe and the glow (OpenGL) renderer. `winit` is a
  direct dependency only to keep its default features (eframe runs with
  `default-features = false`).
- Target: Debian Linux only, one executable. Works offline. Release builds check GitHub for
  updates at launch (setting `check_updates`, on by default).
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
| `src/sheet.rs` | Sheet formats, maximum rows per sheet, row status, sheets on which a pattern fits, split of a long pattern into cards. |
| `src/pattern.rs` | Pattern model, cards of a split pattern (joining rows, row labels), and the plain-text pattern file format, extension `.punch` (notes as `# Note:` lines). |
| `src/chart_file.rs` | Import of StichArt `.chart` files (Protocol Buffers, hand-written reader). |
| `src/history.rs` | Undo/redo. |
| `src/dxf_writer.rs` | ASCII DXF R12 export (hand-written, no DXF crate at runtime). |
| `src/pdf_writer.rs` | PDF card page layout: card at 1:1, row numbers, notes column, test ruler. One page per card. |
| `src/pdf_file.rs` | PDF file writer, one or more pages (hand-written). Draws in mm, origin top left, y down. |
| `src/pdf_text.rs` | Windows-1252 encoding, Helvetica glyph widths, line wrapping for the PDF. |
| `src/settings.rs` | Settings, saved as TOML in `~/.config/knitting-punch-cards/`. |
| `src/canvas.rs` | Screen transform and hit testing for the card view. |
| `src/app.rs` | The eframe app: top bar, side panel, canvas, settings window, dialogs (unsaved changes, StichArt import, PDF notes), drag and drop, update bar, change tracking. |
| `src/updater.rs` | Updater: GitHub release check, download, checksum, atomic replace. No egui. Active only when built with `KPC_UPDATER=1`. |
| `src/desktop.rs` | Desktop integration: MIME type for `*.punch`, menu entry and icon in `~/.local/share`; `force_x11` (X11 on Wayland for drag and drop). No egui. |
| `src/main.rs` | Starts the window: X11 or Wayland backend, app ID, opens a file given as the first argument. |
| `scripts/release.sh` | Tags the `Cargo.toml` version and pushes the tag (starts the release build). |
| `.github/workflows/release.yml` | Release build on a `v*` tag: test, build on Ubuntu 22.04, publish binary + `.sha256`. |

## Rules

- **One geometry, everywhere.** The screen and every export use `geometry.rs`. Never compute a
  hole position or the outline a second time in another module. A small error in the row
  pitch adds up over many rows, and the card does not feed in the machine.
- `geometry.rs`, `sheet.rs`, `pattern.rs`, `chart_file.rs`, `history.rs`, `updater.rs`, `desktop.rs` and the `dxf_*`/`pdf_*` modules must not depend on
  egui. Only `app.rs`, `canvas.rs` and `main.rs` use egui.
- Every action that replaces the card or closes the window goes through
  `PunchCardApp::request`, so that unsaved changes are asked about first. The close check runs
  in `App::logic`, which eframe also calls when the window is minimized.
- Card coordinates: x across the card (0 = left long edge), y along the card (0 = top end
  edge, y goes down). DXF coordinates have y up: the writer flips y.
- DXF export order: all holes first, outline last. A cutter that cuts in file order then cuts the
  outline last, and the card does not move while the holes are cut.
- Never delete pattern rows without a user action. If the rows do not fit on the sheet, show
  a warning and disable export.
- Split cards join with a 4-row overlap (`LOOP_ROWS`): each card except the last ends with
  copies of the next card's first 4 rows. The split rule lives in `sheet::split_cards`, the
  card rows in `Pattern::cards`; the screen and both exports use them.

## Tests

- Unit tests live next to the code (`#[cfg(test)] mod tests`).
- Tests run fully in-process: no network, no file system except temp files (`tempfile`). The
  updater tests use a small HTTP server on `127.0.0.1` inside the test, never the internet.
- The `dxf` and `lopdf` crates are dev-dependencies only. Tests use them to parse the DXF and
  PDF output. To look at a PDF by hand: `qpdf --check file.pdf`, `pdftoppm -png file.pdf out`.
- Never call `desktop::install` in a test: `xdg-mime default` changes the real user
  configuration. Test `write_files` with a temp directory.
- Write the test first, see it fail, then write the code.

## Git

- Commit messages: `<type>: <short description>` (`feat`, `fix`, `chore`, `docs`, …), as in
  `git log`.
- Do not commit `docs/superpowers/**` (design and plan documents). They stay untracked.
- Version tags (`vX.Y.Z`) are allowed when a release makes sense. Release with
  `scripts/release.sh` (see README "Releasing"); the tag must match `version` in `Cargo.toml`.

## Language

Write docs, comments and UI text in simple, direct English (in the style of ASD-STE100):
short sentences, one instruction per sentence, no buzzwords.
