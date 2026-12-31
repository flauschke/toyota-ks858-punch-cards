# KS858 Punch Card Designer

A desktop app to make 12-stitch punch cards for the Toyota KS858 knitting machine.

Click the holes of your pattern on a grid. The app adds the card outline, the feed holes and
the corner holes, and exports:

- **DXF** for a cutting plotter (ASCII DXF R12, mm, one layer per hole type).
- **PDF** at 1:1 scale, to print and cut or punch by hand. The page shows row numbers, the file
  name, the date, your notes and a 100 mm test ruler.

Runs on Linux (Debian), written in Rust with egui. Works offline. Release builds check GitHub
for updates at launch (Settings → Updates turns this off).

## Install

1. Download `knitting-punch-cards-x86_64-linux` and `knitting-punch-cards-x86_64-linux.sha256`
   from the [latest release](https://github.com/flauschke/toyota-ks858-punch-cards/releases/latest).
2. Check the download and install it:

   ```sh
   sha256sum -c knitting-punch-cards-x86_64-linux.sha256
   chmod +x knitting-punch-cards-x86_64-linux
   mkdir -p ~/.local/bin
   mv knitting-punch-cards-x86_64-linux ~/.local/bin/knitting-punch-cards
   ```

The app updates itself in `~/.local/bin`. When a new version is available, a bar at the top of
the window offers the update. After the update, restart the app. In a folder that you cannot
write to (for example `/usr/local/bin`), update by hand.

To open `.punch` files by double-click, see [below](#open-punch-files-by-double-click).

## Build and run

You need a Rust toolchain, Rust 1.95 or newer (install it with `rustup`).

```sh
cargo run --release
```

The binary is `target/release/knitting-punch-cards`.

## Use

- **Click** a position to punch or clear it. **Drag** to paint.
- **Right-click** a row to insert or delete a row.
- **Invert** swaps punched and empty positions in the whole pattern. **Clear all** removes all
  pattern holes.
- **Mouse wheel** zooms, **middle-drag** pans.
- **Loop** (on by default) adds rows 1–4 again at the bottom, so you can join the card into a
  loop.
- **Sheet** sets the paper or mat size and with it the maximum number of rows.
- **Split into several cards** removes that limit (up to 999 rows). See
  [Long patterns](#long-patterns-several-cards).
- **Ctrl+Z** undoes, **Ctrl+Y** (or Ctrl+Shift+Z) redoes, **Ctrl+S** saves. In a text field,
  Ctrl+Z and Ctrl+Y change the text, not the card.
- **Settings…** holds all card dimensions, the DXF option, the update check and the desktop
  options. The card defaults come from a real KS858 card. Check them with a test print before
  you cut your first card.
- **Drag a file onto the window** to open it: a `.punch` pattern opens, a StichArt `.chart` is
  imported. In a Wayland session this needs **Settings… → Desktop → Use X11** (on by default):
  the window library supports drag and drop only on X11, so the app then runs through XWayland.
  If the window looks blurry with your display scaling, turn the setting off and restart the
  app; drag and drop then does not work, Open… and double-click still do.
- **Unsaved changes:** the window title shows `*`. Before New, Open, Import, dropping a file or
  closing the window, the app asks whether to save them.

### Open .punch files by double-click

In **Settings… → Desktop**, click **Open .punch files with this app** once. The app adds a menu
entry, an icon and the `.punch` file type in `~/.local/share`, for the program file that is
running (normally `~/.local/bin/knitting-punch-cards`). Then a double-click on a `.punch` file
in the file manager opens it. If you move the program file, click the button again.

### Long patterns: several cards

Turn on **Split into several cards** below the row count. The app then splits a pattern that is
too long for the sheet into cards, each as long as the sheet allows. The canvas shows the whole
pattern, with a dashed line and "Card 2", "Card 3", … where a new card starts.

- Each card except the last ends with 4 joining rows: copies of the first 4 rows of the next
  card. Put the cards on top of each other with these 4 rows overlapping, as you join a loop.
- With **Loop** on, the last card ends with rows 1–4 of card 1, so the chain closes into a loop.
  With Loop off, the last card ends with its own last row.
- Every card has at least 12 pattern rows. If the last card would get fewer, the card before it
  gives rows to it.
- **Export DXF…** writes one file per card: for the name `scarf.dxf` the app writes
  `scarf-1.dxf`, `scarf-2.dxf`, … in the same folder. Files with these names are replaced.
- **Export PDF…** writes one file with one page per card. Each page says "Card n of m". The row
  numbers count through the whole pattern; joining rows show the number of the row they copy,
  with a `'`.

With only one card, the export is the same as without the option.

### Printing the PDF

Print at **actual size / 100 %**, not "fit to page". Measure the ruler on the printout: it must
be 100 mm long. If it is not, the card will not feed in the machine.

### Test plot

"Test: all positions" exports every hole position. Plot or print it on paper and put a real card
on top against a light, to check the dimensions.

## Files

- **Patterns** are plain text files with the extension `.punch`: one line per row,
  12 characters, `X` = hole, `.` = no hole. Lines that start with `# Note:` hold the notes for
  the PDF. Other lines that start with `#` are comments. You can edit the files by hand. The app
  still opens older pattern files that end in `.txt`.
- **StichArt charts** (`.chart`) can be imported with "Import StichArt…". The background colour
  is "no hole", every other colour is a hole. The rows come onto the card as StichArt shows
  them: top row first, left column at the left.
  - A chart wider than 12 stitches is refused.
  - A narrower chart: the app asks to add empty columns at the left. Stitch 1 stays in the
    right column, as in StichArt.
  - A chart that is too long for the sheet: the app offers the sheet formats on which it fits.
    The rows are never cut.

  The app does not write `.chart` files: save the imported pattern as `.punch`.
- **Settings** are saved in `~/.config/knitting-punch-cards/settings.toml`.

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

See `AGENTS.md` for the code map and the project rules.

## Releasing

1. Change `version` in `Cargo.toml`, then run `cargo build` (updates `Cargo.lock`).
2. Commit `chore: release X.Y.Z` and run `git push origin main`.
3. Run `scripts/release.sh`. It tags `vX.Y.Z` and pushes the tag. It stops if the tag exists,
   if there are uncommitted changes, if `main` is not pushed, or if `Cargo.lock` does not match
   `Cargo.toml`.
4. The tag starts the GitHub Actions workflow. It runs the tests, builds the binary and
   publishes the release with the binary and its checksum.

If the workflow fails before it publishes, delete the tag (`git tag -d vX.Y.Z` and
`git push origin :refs/tags/vX.Y.Z`), fix the problem, push `main` and run the script again.
