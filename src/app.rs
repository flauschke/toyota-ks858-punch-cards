//! The main window: top bar, side panel, card canvas and settings window.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use eframe::egui::{
    self, Color32, Key, KeyboardShortcut, Modifiers, PointerButton, RichText, Vec2,
};

use crate::canvas::{cell_at, cells_on_segment, draw_card};
use crate::chart_file::{Chart, parse_chart};
use crate::desktop;
use crate::dxf_writer::{DxfOptions, write_dxf};
use crate::geometry::{
    COLUMNS, CardDimensions, DEFAULT_PATTERN_ROWS, MIN_PATTERN_ROWS, card_length,
};
use crate::history::History;
use crate::pattern::{
    Card, PATTERN_EXTENSION, Pattern, format_pattern, parse_pattern, with_pattern_extension,
};
use crate::pdf_writer::{PdfInfo, check_pdf_layout, utc_date_today, write_pdf};
use crate::settings::{AppSettings, load_from, save_to};
use crate::sheet::{
    SHEET_FORMATS, SheetFormat, max_pattern_rows, max_total_rows, row_status, sheet_by_name,
    sheets_that_fit, split_cards,
};
use crate::updater::{self, Update};

const APP_NAME: &str = "KS858 Punch Card Designer";
const ERROR_COLOR: Color32 = Color32::from_rgb(0xff, 0x7b, 0x72);
/// Most pattern rows with "split into several cards" on. Keeps the rows field usable.
const SPLIT_ROW_LIMIT: usize = 999;

/// What the update bar shows.
#[derive(Clone, Debug, PartialEq)]
enum UpdateState {
    /// Nothing to show (no check, no update, or the check failed).
    Idle,
    Available(Update),
    Installing(Update),
    Installed(semver::Version),
    Failed {
        reason: String,
        html_url: String,
    },
    /// The user hid the bar until the next launch.
    Hidden,
}

/// A question after a StichArt import.
#[derive(Clone, Debug, PartialEq)]
enum ImportDialog {
    /// The chart is narrower than the card: ask before empty columns are added.
    Narrow { path: PathBuf, chart: Chart },
    /// The imported pattern does not fit on the sheet: offer the sheets on which it fits.
    TooLong { sheets: Vec<SheetFormat> },
}

/// An action that replaces the current card or ends the app. With unsaved changes the app
/// asks first.
#[derive(Clone, Debug, PartialEq)]
enum PendingAction {
    New,
    /// Open this file, or show the open dialog (`None`).
    Open(Option<PathBuf>),
    /// Import this StichArt chart, or show the import dialog (`None`).
    Import(Option<PathBuf>),
    Close,
}

/// A button in the unsaved-changes dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ConfirmAnswer {
    Save,
    DontSave,
    Cancel,
}

/// A button in the import dialog.
enum ImportAction {
    Fill,
    Cancel,
    Sheet(&'static str),
    /// Turn on "split into several cards".
    Split,
}

pub struct PunchCardApp {
    settings: AppSettings,
    saved_settings: AppSettings,
    settings_path: Option<PathBuf>,
    pattern: Pattern,
    history: History,
    file_path: Option<PathBuf>,
    /// Pattern and notes as last saved or opened: the reference for "unsaved changes".
    saved_pattern: Pattern,
    saved_notes: String,
    /// The action waiting for the answer to "save unsaved changes?".
    confirm: Option<PendingAction>,
    /// The window may close (nothing to lose, or the user answered).
    allow_close: bool,
    /// Send the close command in the next frame (after the user answered).
    close_pending: bool,
    /// File name (without extension) of an imported `.chart` file. Used for the default
    /// file names while `file_path` is `None`.
    import_stem: Option<String>,
    import: Option<ImportDialog>,
    zoom: f32,
    pan: Vec2,
    /// Active paint stroke: value to paint and the last pointer position in mm.
    drag: Option<(bool, (f64, f64))>,
    /// Pattern row the open right-click menu belongs to.
    menu_row: Option<usize>,
    status: Option<String>,
    test_all_positions: bool,
    /// Free text saved with the pattern and printed on the PDF.
    notes: String,
    settings_open: bool,
    pdf_dialog_open: bool,
    shown_title: String,
    update: UpdateState,
    update_check_started: bool,
    check_rx: Option<Receiver<Result<Option<Update>, String>>>,
    install_rx: Option<Receiver<Result<(), String>>>,
}

impl PunchCardApp {
    pub fn new(settings_path: Option<PathBuf>) -> Self {
        let (settings, warnings) = settings_path.as_deref().map(load_from).unwrap_or_default();
        let status = (!warnings.is_empty()).then(|| {
            format!(
                "Settings file problems (copy saved as settings.toml.bak): {}",
                warnings.join("; ")
            )
        });
        Self {
            saved_settings: settings.clone(),
            settings,
            settings_path,
            pattern: Pattern::new(DEFAULT_PATTERN_ROWS),
            history: History::default(),
            file_path: None,
            saved_pattern: Pattern::new(DEFAULT_PATTERN_ROWS),
            saved_notes: String::new(),
            confirm: None,
            allow_close: false,
            close_pending: false,
            import_stem: None,
            import: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            drag: None,
            menu_row: None,
            status,
            test_all_positions: false,
            notes: String::new(),
            settings_open: false,
            pdf_dialog_open: false,
            shown_title: String::new(),
            update: UpdateState::Idle,
            update_check_started: false,
            check_rx: None,
            install_rx: None,
        }
    }

    /// Opens a file given at start (double-click in the file manager): a pattern opens, a
    /// StichArt chart is imported, anything else gives a message.
    pub fn open_file(&mut self, path: PathBuf) {
        match drop_action(&path) {
            Ok(action) => self.perform(action),
            Err(e) => self.status = Some(e),
        }
    }

    /// Most card rows on the selected sheet (`None`: card does not fit or bad dimensions).
    fn max_total(&self) -> Option<usize> {
        let sheet = sheet_by_name(&self.settings.sheet);
        max_total_rows(&sheet, self.settings.margin, &self.settings.dimensions)
    }

    /// Most pattern rows the user may add up to (never below the current count,
    /// so a pattern that is too long for the sheet is not cut by a widget).
    fn row_limit(&self) -> usize {
        if self.settings.split_cards {
            return SPLIT_ROW_LIMIT.max(self.pattern.len());
        }
        self.max_total()
            .map(|m| max_pattern_rows(m, self.settings.loop_rows))
            .unwrap_or(0)
            .max(MIN_PATTERN_ROWS)
    }

    /// Records an undo step, then applies `change` to the pattern.
    fn change(&mut self, change: impl FnOnce(&mut Pattern)) {
        let before = self.pattern.clone();
        change(&mut self.pattern);
        if self.pattern != before {
            self.history.record(before);
        }
    }

    fn undo(&mut self) {
        if let Some(p) = self.history.undo(&self.pattern) {
            self.pattern = p;
        }
    }

    fn redo(&mut self) {
        if let Some(p) = self.history.redo(&self.pattern) {
            self.pattern = p;
        }
    }

    /// The pattern rows of each card. One card if the pattern fits on the sheet. With
    /// "split into several cards" on, as many cards as needed. `Err` with a message for the
    /// user if the pattern cannot go on cards of this sheet.
    fn card_ranges(&self) -> Result<Vec<Range<usize>>, String> {
        let rows = self.pattern.len();
        let with_loop = self.settings.loop_rows;
        if self.settings.split_cards {
            let max = self
                .max_total()
                .ok_or("The card does not fit on this sheet. Export is disabled.")?;
            return split_cards(rows, max, with_loop);
        }
        if row_status(rows, with_loop, self.max_total()).fits {
            Ok(vec![0..rows])
        } else {
            Err(
                "Does not fit on the sheet. Remove rows, pick a larger sheet or turn on \
                 \"Split into several cards\". Export is disabled."
                    .into(),
            )
        }
    }

    /// The cards that go into an export. With the test option, every position is punched.
    fn export_cards(&self) -> Vec<Card> {
        let ranges = self.card_ranges().unwrap_or_default();
        let mut cards = self.pattern.cards(&ranges, self.settings.loop_rows);
        if self.test_all_positions {
            for card in &mut cards {
                card.rows.fill([true; COLUMNS]);
            }
        }
        cards
    }

    fn can_export(&self) -> bool {
        self.card_ranges().is_ok() && self.settings.dimensions.validate().is_ok()
    }

    /// `true` if the pattern or the notes changed since the last save, open or New.
    fn is_dirty(&self) -> bool {
        self.pattern != self.saved_pattern || self.notes != self.saved_notes
    }

    /// Runs `action` now, or asks first when there are unsaved changes.
    fn request(&mut self, action: PendingAction) {
        if self.is_dirty() {
            self.confirm = Some(action);
        } else {
            self.perform(action);
        }
    }

    /// The answer to "save unsaved changes?".
    fn answer(&mut self, answer: ConfirmAnswer) {
        let Some(action) = self.confirm.take() else {
            return;
        };
        match answer {
            ConfirmAnswer::Cancel => {}
            ConfirmAnswer::DontSave => self.perform(action),
            ConfirmAnswer::Save => {
                self.save();
                // The save dialog was cancelled or the write failed: keep the work.
                if !self.is_dirty() {
                    self.perform(action);
                }
            }
        }
    }

    fn perform(&mut self, action: PendingAction) {
        match action {
            PendingAction::New => self.new_pattern(),
            PendingAction::Open(Some(path)) => self.open_path(path),
            PendingAction::Open(None) => self.open(),
            PendingAction::Import(Some(path)) => self.import_path(path),
            PendingAction::Import(None) => self.import(),
            PendingAction::Close => {
                self.allow_close = true;
                self.close_pending = true;
            }
        }
    }

    fn mark_saved(&mut self) {
        self.saved_pattern = self.pattern.clone();
        self.saved_notes = self.notes.clone();
    }

    fn new_pattern(&mut self) {
        self.change(|p| *p = Pattern::new(DEFAULT_PATTERN_ROWS));
        self.notes.clear();
        self.mark_saved();
        self.file_path = None;
        self.import_stem = None;
        self.status = None;
    }

    fn open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Punch card pattern", &[PATTERN_EXTENSION, "txt"])
            .pick_file()
        {
            self.open_path(path);
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        let result = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| parse_pattern(&text));
        match result {
            Ok(parsed) => {
                self.change(|p| *p = parsed.pattern);
                self.notes = parsed.notes;
                self.status = parsed
                    .padded
                    .then(|| "Pattern had fewer than 12 rows: empty rows added.".to_string());
                self.import_stem = None;
                self.file_path = Some(path);
                self.mark_saved();
            }
            Err(e) => self.status = Some(format!("Cannot open {}: {e}", path.display())),
        }
    }

    fn import(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("StichArt chart", &["chart"])
            .pick_file()
        {
            self.import_path(path);
        }
    }

    /// Reads a StichArt chart. A narrow chart first asks to add empty columns.
    fn import_path(&mut self, path: PathBuf) {
        let result = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| parse_chart(&bytes));
        match result {
            Ok(chart) if chart.width() < COLUMNS => {
                self.import = Some(ImportDialog::Narrow { path, chart });
            }
            Ok(chart) => self.apply_import(path, chart),
            Err(e) => self.status = Some(format!("Cannot import {}: {e}", path.display())),
        }
    }

    /// "Add empty columns" in the narrow chart dialog.
    fn fill_narrow_chart(&mut self) {
        if let Some(ImportDialog::Narrow { path, chart }) = self.import.take() {
            self.apply_import(path, chart);
        }
    }

    fn cancel_import(&mut self) {
        self.import = None;
    }

    /// A sheet button in the dialog for a pattern that is too long.
    fn choose_sheet(&mut self, name: &str) {
        self.settings.sheet = name.to_string();
        self.import = None;
        self.status = Some(format!("Sheet changed to {name}."));
    }

    /// Loads the chart. The import gets no `file_path`, so that Save asks for a new file
    /// and does not write over the chart. A pattern that is too long for the sheet opens
    /// the sheet dialog.
    fn apply_import(&mut self, path: PathBuf, chart: Chart) {
        let added = COLUMNS - chart.width();
        let parsed = chart.into_pattern();
        self.change(|p| *p = parsed.pattern);
        self.notes = parsed.notes;
        self.import_stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        self.file_path = None;
        let mut status = vec![format!("Imported {}.", path.display())];
        if added > 0 {
            status.push(format!("{added} empty columns added at the left."));
        }
        if parsed.padded {
            status.push("Pattern had fewer than 12 rows: empty rows added.".into());
        }
        status.push(format!("Save it as a pattern file (.{PATTERN_EXTENSION})."));
        self.status = Some(status.join(" "));
        let (rows, with_loop) = (self.pattern.len(), self.settings.loop_rows);
        if !self.settings.split_cards && !row_status(rows, with_loop, self.max_total()).fits {
            let sheets = sheets_that_fit(
                rows,
                with_loop,
                self.settings.margin,
                &self.settings.dimensions,
            );
            self.import = Some(ImportDialog::TooLong { sheets });
        }
    }

    fn save(&mut self) {
        match self.file_path.clone() {
            Some(path) => self.write_pattern(path),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) {
        let name = format!(
            "{}.{PATTERN_EXTENSION}",
            self.file_stem().unwrap_or_else(|| "pattern".into())
        );
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Punch card pattern", &[PATTERN_EXTENSION])
            .set_file_name(name)
            .save_file()
        {
            // The dialog asked about overwriting only for the name as typed.
            if let Some(existing) = overwrite_conflict(&path) {
                let name = existing.file_name().unwrap_or_default().to_string_lossy();
                let replace = rfd::MessageDialog::new()
                    .set_title("Replace file?")
                    .set_description(format!("{name} already exists. Replace it?"))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show();
                if replace != rfd::MessageDialogResult::Yes {
                    self.status = Some(format!("Not saved: {name} already exists."));
                    return;
                }
            }
            self.write_pattern(with_pattern_extension(path));
        }
    }

    fn write_pattern(&mut self, path: PathBuf) {
        match std::fs::write(&path, format_pattern(&self.pattern, &self.notes)) {
            Ok(()) => {
                self.status = Some(format!("Saved {}", path.display()));
                self.file_path = Some(path);
                self.mark_saved();
            }
            Err(e) => self.status = Some(format!("Cannot save {}: {e}", path.display())),
        }
    }

    fn export_dxf(&mut self) {
        if !self.can_export() {
            return;
        }
        let name = self.file_stem().unwrap_or_else(|| "punch-card".into()) + ".dxf";
        let Some(chosen) = rfd::FileDialog::new()
            .add_filter("DXF", &["dxf"])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        let options = DxfOptions {
            holes_as_polygons: self.settings.holes_as_polygons,
        };
        let sheet = sheet_by_name(&self.settings.sheet);
        let cards = self.export_cards();
        let paths = card_file_paths(&chosen, cards.len());
        for (card, path) in cards.iter().zip(&paths) {
            let text = write_dxf(&self.settings.dimensions, &card.rows, &sheet, options);
            if let Err(e) = std::fs::write(path, text) {
                self.status = Some(format!("Cannot export {}: {e}", path.display()));
                return;
            }
        }
        let mut status = match paths.as_slice() {
            [one] => format!("Exported {}", one.display()),
            _ => {
                let names: Vec<String> = paths
                    .iter()
                    .filter_map(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .collect();
                let folder = chosen.parent().unwrap_or(Path::new(""));
                format!(
                    "Exported {} cards to {}: {}",
                    paths.len(),
                    folder.display(),
                    names.join(", ")
                )
            }
        };
        let stale: Vec<String> = stale_card_files(&chosen, cards.len())
            .iter()
            .filter_map(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .collect();
        if !stale.is_empty() {
            status.push_str(&format!(
                ". Card files from an older export are still in the folder: {}. Delete them, \
                 so that you do not cut them by mistake.",
                stale.join(", ")
            ));
        }
        self.status = Some(status);
    }

    fn export_pdf(&mut self) {
        if !self.can_export() {
            return;
        }
        let name = self.file_stem().unwrap_or_else(|| "punch-card".into()) + ".pdf";
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        let info = PdfInfo {
            file_name: self
                .file_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map_or("untitled".into(), |n| n.to_string_lossy().into_owned()),
            date: utc_date_today(),
            notes: self.notes.clone(),
        };
        let result = write_pdf(
            &self.settings.dimensions,
            &self.export_cards(),
            &sheet_by_name(&self.settings.sheet),
            self.settings.margin,
            &info,
        )
        .and_then(|out| {
            std::fs::write(&path, out.bytes)
                .map(|()| out.notes_cut)
                .map_err(|e| e.to_string())
        });
        self.status = Some(match result {
            Ok(notes_cut) => {
                let mut text =
                    format!("Exported {}. Print at actual size (100 %).", path.display());
                if notes_cut {
                    text.push_str(" Notes were too long and were cut.");
                }
                text
            }
            Err(e) => format!("Cannot export {}: {e}", path.display()),
        });
    }

    fn file_stem(&self) -> Option<String> {
        self.file_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .or_else(|| self.import_stem.clone())
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui) {
        let cmd = |key| KeyboardShortcut::new(Modifiers::COMMAND, key);
        let cmd_shift = |key| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, key);
        // In a text field (notes, number fields), undo/redo belong to the text.
        let text_focused = ui.ctx().text_edit_focused();
        let (redo, undo, save) = ui.input_mut(|i| {
            let save = i.consume_shortcut(&cmd(Key::S));
            if text_focused {
                return (false, false, save);
            }
            let redo = i.consume_shortcut(&cmd_shift(Key::Z)) || i.consume_shortcut(&cmd(Key::Y));
            let undo = i.consume_shortcut(&cmd(Key::Z));
            (redo, undo, save)
        });
        if redo {
            self.redo();
        }
        if undo {
            self.undo();
        }
        if save {
            self.save();
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("New").clicked() {
                self.request(PendingAction::New);
            }
            if ui.button("Open…").clicked() {
                self.request(PendingAction::Open(None));
            }
            if ui.button("Import StichArt…").clicked() {
                self.request(PendingAction::Import(None));
            }
            if ui.button("Save").clicked() {
                self.save();
            }
            if ui.button("Save as…").clicked() {
                self.save_as();
            }
            ui.separator();
            if ui
                .add_enabled(self.can_export(), egui::Button::new("Export DXF…"))
                .clicked()
            {
                self.export_dxf();
            }
            let pdf_layout = check_pdf_layout(
                &self.settings.dimensions,
                &sheet_by_name(&self.settings.sheet),
                self.settings.margin,
            );
            let mut pdf_button = ui.add_enabled(
                self.can_export() && pdf_layout.is_ok(),
                egui::Button::new("Export PDF…"),
            );
            if let Err(reason) = &pdf_layout {
                pdf_button = pdf_button.on_disabled_hover_text(reason);
            }
            if pdf_button.clicked() {
                self.pdf_dialog_open = true;
            }
            ui.separator();
            if ui
                .add_enabled(self.history.can_undo(), egui::Button::new("Undo"))
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(self.history.can_redo(), egui::Button::new("Redo"))
                .clicked()
            {
                self.redo();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Settings…").clicked() {
                    self.settings_open = true;
                }
            });
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.heading("Card");
        ui.add_space(6.0);

        egui::Grid::new("card_grid")
            .num_columns(2)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                ui.label("Sheet");
                egui::ComboBox::from_id_salt("sheet")
                    .width(150.0)
                    .selected_text(self.settings.sheet.clone())
                    .show_ui(ui, |ui| {
                        for sheet in SHEET_FORMATS {
                            let fits = max_total_rows(
                                &sheet,
                                self.settings.margin,
                                &self.settings.dimensions,
                            )
                            .is_some();
                            let label = if fits {
                                sheet.name.to_string()
                            } else {
                                format!("{} (too narrow)", sheet.name)
                            };
                            let selected = self.settings.sheet == sheet.name;
                            if ui
                                .add_enabled(fits, egui::Button::selectable(selected, label))
                                .clicked()
                            {
                                self.settings.sheet = sheet.name.to_string();
                            }
                        }
                    });
                ui.end_row();

                ui.label("Margin");
                ui.add(
                    egui::DragValue::new(&mut self.settings.margin)
                        .range(0.0..=50.0)
                        .speed(0.1)
                        .max_decimals(1)
                        .suffix(" mm")
                        .update_while_editing(false),
                );
                ui.end_row();

                let limit = self.row_limit();
                ui.label("Pattern rows");
                let mut rows = self.pattern.len();
                let upper = limit.max(rows);
                if rows_field(ui, &mut rows, upper).changed() {
                    self.change(|p| p.resize(rows, upper));
                }
                ui.end_row();

                ui.label("");
                ui.horizontal(|ui| {
                    let len = self.pattern.len();
                    if ui
                        .add_enabled(len > MIN_PATTERN_ROWS, egui::Button::new("− row"))
                        .clicked()
                    {
                        self.change(|p| p.resize(len - 1, len));
                    }
                    if ui
                        .add_enabled(len < limit, egui::Button::new("+ row"))
                        .clicked()
                    {
                        self.change(|p| p.resize(len + 1, limit));
                    }
                });
                ui.end_row();
            });
        let hint = if self.settings.split_cards {
            format!("{MIN_PATTERN_ROWS} or more, split into cards")
        } else {
            format!("{MIN_PATTERN_ROWS} … {} on this sheet", self.row_limit())
        };
        ui.label(RichText::new(hint).small().weak());
        ui.add_space(4.0);
        ui.checkbox(&mut self.settings.split_cards, "Split into several cards");
        ui.label(
            RichText::new("Long patterns: one card per sheet, joined with 4 rows overlap.")
                .small()
                .weak(),
        );
        ui.checkbox(
            &mut self.settings.loop_rows,
            "Loop: add rows 1–4 again at the bottom",
        );

        ui.separator();
        let status = row_status(
            self.pattern.len(),
            self.settings.loop_rows,
            self.max_total(),
        );
        let ranges = self.card_ranges();
        // Card rows (own rows + copies) of each card.
        let card_totals: Vec<usize> = ranges
            .as_deref()
            .map(|r| self.pattern.cards(r, self.settings.loop_rows))
            .unwrap_or_default()
            .iter()
            .map(|c| c.rows.len())
            .collect();
        let longest = if card_totals.len() > 1 {
            let parts: Vec<String> = card_totals.iter().map(usize::to_string).collect();
            ui.horizontal(|ui| {
                ui.label("Cards");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = format!("{}: {} rows", card_totals.len(), parts.join(" + "));
                    ui.label(RichText::new(text).strong());
                });
            });
            card_totals.iter().copied().max().unwrap_or(0)
        } else {
            let max_text = status.max_total.map_or("–".to_string(), |m| m.to_string());
            ui.horizontal(|ui| {
                ui.label("Rows on card");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = RichText::new(format!("{} / {max_text} max", status.total)).strong();
                    ui.label(if ranges.is_ok() {
                        text
                    } else {
                        text.color(ERROR_COLOR)
                    });
                });
            });
            status.total
        };
        if let Err(e) = &ranges {
            ui.label(RichText::new(e).color(ERROR_COLOR));
        }
        ui.horizontal(|ui| {
            ui.label(if card_totals.len() > 1 {
                "Longest card"
            } else {
                "Card length"
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let length = card_length(&self.settings.dimensions, longest);
                ui.label(RichText::new(format!("{length:.1} mm")).strong());
            });
        });

        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Clear all").clicked() {
                self.change(Pattern::clear);
            }
            if ui
                .button("Invert")
                .on_hover_text("Punched positions become empty, empty positions become punched.")
                .clicked()
            {
                self.change(Pattern::invert);
            }
        });
        ui.checkbox(&mut self.test_all_positions, "Test: all positions");
        ui.label(
            RichText::new("Export only, for a pen test plot on paper.")
                .small()
                .weak(),
        );

        if let Err(e) = self.settings.dimensions.validate() {
            ui.separator();
            ui.label(RichText::new(format!("Card dimensions: {e}")).color(ERROR_COLOR));
        }
        if let Some(status) = &self.status {
            ui.separator();
            ui.label(RichText::new(status).small());
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let dims = self.settings.dimensions.clone();
        if dims.validate().is_err() {
            ui.centered_and_justified(|ui| ui.label("Fix the card dimensions in Settings."));
            return;
        }
        let card_rows = self.pattern.card_rows(self.settings.loop_rows);
        // Pattern row where card 2, 3, … starts.
        let splits: Vec<usize> = self
            .card_ranges()
            .unwrap_or_default()
            .iter()
            .skip(1)
            .map(|r| r.start)
            .collect();
        let (out, view) = draw_card(
            ui,
            &dims,
            self.pattern.rows(),
            &card_rows,
            &splits,
            self.zoom,
            self.pan,
        );
        let response = &out.response;
        let pattern_rows = self.pattern.len();

        // Paint with the primary button: the first cell decides punch or clear.
        let primary_down = ui.input(|i| i.pointer.primary_down());
        match response.interact_pointer_pos() {
            Some(pos) if primary_down && response.is_pointer_button_down_on() => {
                let mm = view.to_mm(pos);
                match self.drag {
                    None => {
                        if let Some((r, c)) = cell_at(&dims, mm, pattern_rows) {
                            let value = !self.pattern.get(r, c);
                            self.change(|p| p.set(r, c, value));
                            self.drag = Some((value, mm));
                        }
                    }
                    Some((value, last)) => {
                        for (r, c) in cells_on_segment(&dims, last, mm, pattern_rows) {
                            self.pattern.set(r, c, value);
                        }
                        self.drag = Some((value, mm));
                    }
                }
            }
            _ => self.drag = None,
        }

        // Zoom around the pointer with the mouse wheel.
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if let (Some(pointer), true) = (response.hover_pos(), scroll != 0.0) {
            let new_zoom = (self.zoom * (scroll / 200.0).exp()).clamp(0.5, 8.0);
            let mm = view.to_mm(pointer);
            let fit_origin = view.origin - self.pan;
            let fit_scale = view.scale / self.zoom;
            let mm_vec = Vec2::new(mm.0 as f32, mm.1 as f32);
            self.pan = pointer - fit_origin - mm_vec * fit_scale * new_zoom;
            self.zoom = new_zoom;
        }
        // Pan with the middle button; double-click it to reset.
        if response.dragged_by(PointerButton::Middle) {
            self.pan += response.drag_delta();
        }
        if response.double_clicked_by(PointerButton::Middle) {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }

        if response.secondary_clicked() {
            self.menu_row = out.hovered_row;
        }
        let limit = self.row_limit();
        let menu_row = self.menu_row;
        let mut action = None;
        response.context_menu(|ui| match menu_row {
            Some(row) => {
                ui.label(RichText::new(format!("Row {}", row + 1)).weak());
                if ui
                    .add_enabled(
                        self.pattern.len() < limit,
                        egui::Button::new("Insert row above"),
                    )
                    .clicked()
                {
                    action = Some((row, true));
                    ui.close();
                }
                if ui
                    .add_enabled(
                        self.pattern.len() > MIN_PATTERN_ROWS,
                        egui::Button::new("Delete row"),
                    )
                    .clicked()
                {
                    action = Some((row, false));
                    ui.close();
                }
            }
            None => {
                ui.label("Right-click on a pattern row.");
            }
        });
        match action {
            Some((row, true)) => self.change(|p| {
                p.insert_row(row, limit);
            }),
            Some((row, false)) => self.change(|p| {
                p.delete_row(row);
            }),
            None => {}
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let mut register = false;
        let settings = &mut self.settings;
        egui::Window::new("Settings")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::CollapsingHeader::new("Card dimensions")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("All values in mm, centre to centre. Defaults: your KS858 sample card.")
                                .small()
                                .weak(),
                        );
                        dimensions_grid(ui, &mut settings.dimensions);
                        if ui.button("Reset to defaults").clicked() {
                            settings.dimensions = CardDimensions::default();
                        }
                        if let Err(e) = settings.dimensions.validate() {
                            ui.label(RichText::new(e).color(ERROR_COLOR));
                        }
                    });
                egui::CollapsingHeader::new("DXF export")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.checkbox(&mut settings.holes_as_polygons, "Write holes as polygons");
                        ui.label(
                            RichText::new(
                                "Compatibility mode for cutter software that does not read circles. Off: true circles.",
                            )
                            .small()
                            .weak(),
                        );
                    });
                egui::CollapsingHeader::new("Updates")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.add_enabled(
                            updater::enabled(),
                            egui::Checkbox::new(
                                &mut settings.check_updates,
                                "Check for updates at launch",
                            ),
                        );
                        if !updater::enabled() {
                            ui.label(RichText::new("Only in release builds.").small().weak());
                        }
                    });
                egui::CollapsingHeader::new("Desktop")
                    .default_open(true)
                    .show(ui, |ui| {
                        register = ui.button("Open .punch files with this app").clicked();
                        let exe = updater::running_exe()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|e| e);
                        ui.label(
                            RichText::new(format!(
                                "Adds a menu entry and lets a double-click on a .punch file \
                                 open this program: {exe}"
                            ))
                            .small()
                            .weak(),
                        );
                        ui.add_space(6.0);
                        ui.checkbox(
                            &mut settings.use_x11,
                            "Use X11 (enables drag and drop on Wayland)",
                        );
                        ui.label(
                            RichText::new(
                                "Wayland sessions only. Takes effect after a restart. Turn it \
                                 off if the window looks blurry.",
                            )
                            .small()
                            .weak(),
                        );
                    });
            });
        self.settings_open = open;
        if register {
            self.register_file_type();
        }
    }

    /// "Open .punch files with this app": menu entry, icon and file type for this program.
    fn register_file_type(&mut self) {
        let result = updater::running_exe().and_then(|exe| {
            let data_home = desktop::data_home().ok_or("no home directory found")?;
            desktop::install(&exe, &data_home)
        });
        self.status = Some(match result {
            Ok(message) => message,
            Err(e) => format!("Cannot register the file type: {e}"),
        });
    }

    /// Starts the update check once, at launch, in release builds with the setting on.
    fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.update_check_started {
            return;
        }
        self.update_check_started = true;
        if !updater::enabled() || !self.settings.check_updates {
            return;
        }
        let ctx = ctx.clone();
        self.check_rx = Some(updater::spawn(
            || updater::check(updater::LATEST_RELEASE_URL, env!("CARGO_PKG_VERSION")),
            move || ctx.request_repaint(),
        ));
    }

    /// Takes the results of the background check and install, if they have arrived.
    fn poll_updates(&mut self) {
        if let Some(result) = self.check_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.check_rx = None;
            // A failed check shows nothing: the app works offline.
            if let Ok(Some(update)) = result {
                self.update = UpdateState::Available(update);
            }
        }
        if let Some(result) = self.install_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.install_rx = None;
            if let UpdateState::Installing(update) = &self.update {
                self.update = match result {
                    Ok(()) => UpdateState::Installed(update.version.clone()),
                    Err(reason) => UpdateState::Failed {
                        reason,
                        html_url: update.html_url.clone(),
                    },
                };
            }
        }
    }

    fn start_install(&mut self, update: Update, ctx: &egui::Context) {
        let exe = match updater::running_exe() {
            Ok(exe) => exe,
            Err(reason) => {
                self.update = UpdateState::Failed {
                    reason,
                    html_url: update.html_url,
                };
                return;
            }
        };
        let ctx = ctx.clone();
        let job_update = update.clone();
        self.install_rx = Some(updater::spawn(
            move || updater::download_and_install(&job_update, &exe),
            move || ctx.request_repaint(),
        ));
        self.update = UpdateState::Installing(update);
    }

    /// The bar above the top bar: update available, download running, done or failed.
    fn update_bar(&mut self, ui: &mut egui::Ui) {
        let state = self.update.clone();
        let mut hide = false;
        let mut install = None;
        let open = |ui: &mut egui::Ui, url: &str| {
            if ui.button("What's new").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        };
        ui.horizontal(|ui| match &state {
            UpdateState::Available(update) => {
                ui.label(format!("Version {} is available.", update.version));
                if ui.button("Update").clicked() {
                    install = Some(update.clone());
                }
                open(ui, &update.html_url);
                hide = ui.button("Hide").clicked();
            }
            UpdateState::Installing(update) => {
                ui.spinner();
                ui.label(format!("Downloading version {}…", update.version));
            }
            UpdateState::Installed(version) => {
                ui.label(format!("Updated to {version}. Restart the app to use it."));
                hide = ui.button("Hide").clicked();
            }
            UpdateState::Failed { reason, html_url } => {
                ui.label(RichText::new(format!("Update failed: {reason}")).color(ERROR_COLOR));
                open(ui, html_url);
                hide = ui.button("Hide").clicked();
            }
            UpdateState::Idle | UpdateState::Hidden => {}
        });
        if hide {
            self.update = UpdateState::Hidden;
        }
        if let Some(update) = install {
            self.start_install(update, ui.ctx());
        }
    }

    /// Notes for the PDF, then the save dialog.
    fn pdf_window(&mut self, ctx: &egui::Context) {
        if !self.pdf_dialog_open {
            return;
        }
        let mut open = true;
        let mut choose_file = false;
        let mut cancel = false;
        egui::Window::new("Export PDF")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label("Notes (optional, printed next to the card):");
                ui.add(
                    egui::TextEdit::multiline(&mut self.notes)
                        .desired_width(320.0)
                        .desired_rows(8),
                );
                ui.label(
                    RichText::new("Notes are saved with the pattern on Save.")
                        .small()
                        .weak(),
                );
                ui.horizontal(|ui| {
                    choose_file = ui.button("Choose file…").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        self.pdf_dialog_open = open && !choose_file && !cancel;
        if choose_file {
            self.export_pdf();
        }
    }

    /// "Save unsaved changes?" before an action that replaces the card or closes the app.
    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(action) = &self.confirm else {
            return;
        };
        let what = match self.file_path.as_ref().and_then(|p| p.file_name()) {
            Some(name) => format!("\"{}\" has unsaved changes.", name.to_string_lossy()),
            None => "The card has unsaved changes.".to_string(),
        };
        let before = match action {
            PendingAction::New => "starting a new card".to_string(),
            PendingAction::Open(Some(path)) => format!(
                "opening \"{}\"",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            PendingAction::Open(None) => "opening another file".to_string(),
            PendingAction::Import(_) => "importing".to_string(),
            PendingAction::Close => "closing".to_string(),
        };
        let mut answer = None;
        let response = egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.heading("Unsaved changes");
            ui.label(what);
            ui.label(format!("Save them before {before}?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    answer = Some(ConfirmAnswer::Save);
                }
                if ui.button("Don't save").clicked() {
                    answer = Some(ConfirmAnswer::DontSave);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(ConfirmAnswer::Cancel);
                }
            });
        });
        if answer.is_none() && response.should_close() {
            answer = Some(ConfirmAnswer::Cancel);
        }
        if let Some(answer) = answer {
            self.answer(answer);
        }
    }

    /// Files dropped on the window: open a pattern, import a chart. Shows a hint while a file
    /// is dragged over the window.
    fn handle_drops(&mut self, ctx: &egui::Context) {
        let (hovering, dropped) = ctx.input(|i| {
            let dropped: Vec<PathBuf> = i
                .raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect();
            (!i.raw.hovered_files.is_empty(), dropped)
        });
        if hovering {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_hint"),
            ));
            let rect = ctx.content_rect();
            painter.rect_filled(rect, 0.0, Color32::from_black_alpha(160));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop a .punch or .chart file to open it",
                egui::FontId::proportional(22.0),
                Color32::WHITE,
            );
        }
        let Some(first) = dropped.first() else {
            return;
        };
        match drop_action(first) {
            Ok(action) => {
                self.request(action);
                if dropped.len() > 1 {
                    self.status = Some(format!(
                        "Opened only {}: drop one file at a time.",
                        first.display()
                    ));
                }
            }
            Err(e) => self.status = Some(e),
        }
    }

    /// Closing the window with unsaved changes asks first.
    fn handle_close(&mut self, ctx: &egui::Context) {
        if self.close_pending {
            self.close_pending = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            self.request(PendingAction::Close);
            if self.allow_close {
                // Nothing to lose: the window is already closing.
                self.close_pending = false;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                // A minimized or covered window must come to the front to show the question.
                if ctx.input(|i| i.viewport().minimized == Some(true)) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
    }

    /// The questions after a StichArt import.
    fn import_window(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.import else {
            return;
        };
        let mut action = None;
        let response = egui::Modal::new(egui::Id::unique("import_dialog")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            match dialog {
                ImportDialog::Narrow { chart, .. } => {
                    let width = chart.width();
                    let added = COLUMNS - width;
                    let stitches = if added == 1 {
                        format!("stitch {COLUMNS}")
                    } else {
                        format!("stitches {}–{COLUMNS}", width + 1)
                    };
                    ui.heading("Chart is too narrow");
                    ui.label(format!(
                        "The chart is {width} stitches wide. The card has {COLUMNS} columns."
                    ));
                    ui.label(format!(
                        "Add {added} empty columns at the left ({stitches})?"
                    ));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Add empty columns").clicked() {
                            action = Some(ImportAction::Fill);
                        }
                        if ui.button("Cancel").clicked() {
                            action = Some(ImportAction::Cancel);
                        }
                    });
                }
                ImportDialog::TooLong { sheets } => {
                    let total = row_status(
                        self.pattern.len(),
                        self.settings.loop_rows,
                        self.max_total(),
                    )
                    .total;
                    ui.heading("Pattern is too long for the sheet");
                    ui.label(format!(
                        "The card has {total} rows. They do not fit on {}.",
                        self.settings.sheet
                    ));
                    ui.add_space(6.0);
                    if sheets.is_empty() {
                        ui.label("The card does not fit on any sheet format.");
                    } else {
                        ui.label("Change the sheet format to:");
                        for sheet in sheets {
                            if ui.button(sheet.name).clicked() {
                                action = Some(ImportAction::Sheet(sheet.name));
                            }
                        }
                    }
                    ui.add_space(6.0);
                    ui.label(format!(
                        "Or split the pattern into several cards for {}:",
                        self.settings.sheet
                    ));
                    if ui
                        .button("Split into cards")
                        .on_hover_text(
                            "Each card is as long as the sheet allows. \
                             The cards join with 4 rows overlap.",
                        )
                        .clicked()
                    {
                        action = Some(ImportAction::Split);
                    }
                    ui.add_space(6.0);
                    if ui
                        .button(format!("Keep {}", self.settings.sheet))
                        .on_hover_text("Export stays off until the card fits.")
                        .clicked()
                    {
                        action = Some(ImportAction::Cancel);
                    }
                }
            }
        });
        if action.is_none() && response.should_close() {
            action = Some(ImportAction::Cancel);
        }
        if let Some(action) = action {
            self.import_action(action);
        }
    }

    /// Does what a button in the import dialog asks for.
    fn import_action(&mut self, action: ImportAction) {
        match action {
            ImportAction::Fill => self.fill_narrow_chart(),
            ImportAction::Cancel => self.cancel_import(),
            ImportAction::Sheet(name) => self.choose_sheet(name),
            ImportAction::Split => {
                self.settings.split_cards = true;
                self.import = None;
                self.status = Some("\"Split into several cards\" is on.".into());
            }
        }
    }

    fn persist_settings(&mut self, ui: &egui::Ui) {
        if self.settings == self.saved_settings || ui.input(|i| i.pointer.any_down()) {
            return;
        }
        self.saved_settings = self.settings.clone();
        if let Some(path) = &self.settings_path
            && let Err(e) = save_to(path, &self.settings)
        {
            self.status = Some(format!("Cannot save settings: {e}"));
        }
    }

    fn update_title(&mut self, ui: &egui::Ui) {
        let name = self.file_stem().unwrap_or_else(|| "untitled".into());
        let unsaved = if self.is_dirty() { "*" } else { "" };
        let title = format!("{APP_NAME} — {name}{unsaved}");
        if title != self.shown_title {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.shown_title = title;
        }
    }
}

/// The files for an export of `cards` cards: the chosen path for one card, else
/// `<stem>-1.<ext>`, `<stem>-2.<ext>`, … in the same folder.
fn card_file_paths(chosen: &Path, cards: usize) -> Vec<PathBuf> {
    if cards == 1 {
        return vec![chosen.to_path_buf()];
    }
    (1..=cards).map(|n| numbered_path(chosen, n)).collect()
}

/// Numbered card files `<stem>-<n>.<ext>` from an older export that this export of `cards`
/// cards does not replace. The user could cut such a file by mistake.
fn stale_card_files(chosen: &Path, cards: usize) -> Vec<PathBuf> {
    let first = if cards == 1 { 1 } else { cards + 1 };
    (first..)
        .map(|n| numbered_path(chosen, n))
        .take_while(|path| path.exists())
        .collect()
}

/// `<stem>-<n>.<ext>` next to `chosen`.
fn numbered_path(chosen: &Path, n: usize) -> PathBuf {
    let stem = chosen.file_stem().unwrap_or_default().to_string_lossy();
    let extension = chosen
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    chosen.with_file_name(format!("{stem}-{n}{extension}"))
}

/// The existing file that Save As would overwrite without the dialog having asked: the user
/// typed a name without extension, the app adds `.punch`, and that file exists.
fn overwrite_conflict(chosen: &std::path::Path) -> Option<PathBuf> {
    let target = with_pattern_extension(chosen.to_path_buf());
    (target != chosen && target.exists()).then_some(target)
}

/// What to do with a file dropped on the window, by its extension.
fn drop_action(path: &std::path::Path) -> Result<PendingAction, String> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        PATTERN_EXTENSION | "txt" => Ok(PendingAction::Open(Some(path.to_path_buf()))),
        "chart" => Ok(PendingAction::Import(Some(path.to_path_buf()))),
        _ => Err(format!(
            "Cannot open {}: drop a .{PATTERN_EXTENSION} pattern or a StichArt .chart file.",
            path.display()
        )),
    }
}

/// The pattern rows number field.
fn rows_field(ui: &mut egui::Ui, rows: &mut usize, upper: usize) -> egui::Response {
    ui.add(
        egui::DragValue::new(rows)
            .range(MIN_PATTERN_ROWS..=upper)
            .speed(0.2)
            // Apply only on Enter or focus loss: typing "30" must not pass through 3 (cut to 12).
            .update_while_editing(false),
    )
}

fn dimensions_grid(ui: &mut egui::Ui, d: &mut CardDimensions) {
    let CardDimensions {
        width,
        narrow_width,
        narrow_length,
        corner_cut,
        pattern_hole_diameter,
        column_pitch,
        first_column_x,
        row_pitch,
        first_row_y,
        feed_hole_diameter,
        feed_hole_x,
        corner_hole_diameter,
        corner_hole_x,
        corner_hole_y1,
        corner_hole_y2,
    } = d;
    let fields: [(&str, &mut f64); 15] = [
        ("Card width", width),
        ("Narrow end: width", narrow_width),
        ("Narrow end: length", narrow_length),
        ("Corner cut (45°)", corner_cut),
        ("Pattern hole diameter", pattern_hole_diameter),
        ("Column pitch", column_pitch),
        ("First column from long edge", first_column_x),
        ("Row pitch", row_pitch),
        ("First row from end edge", first_row_y),
        ("Feed hole diameter", feed_hole_diameter),
        ("Feed hole line from long edge", feed_hole_x),
        ("Corner hole diameter", corner_hole_diameter),
        ("Corner hole from narrow edge", corner_hole_x),
        ("Corner hole 1 from end edge", corner_hole_y1),
        ("Corner hole 2 from end edge", corner_hole_y2),
    ];
    egui::Grid::new("dimensions")
        .num_columns(2)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            for (label, value) in fields {
                ui.label(label);
                ui.add(
                    egui::DragValue::new(value)
                        .speed(0.05)
                        .range(0.0..=1000.0)
                        .max_decimals(3)
                        .suffix(" mm")
                        .update_while_editing(false),
                );
                ui.end_row();
            }
        });
}

impl eframe::App for PunchCardApp {
    /// Runs every frame, also when the window is minimized or covered and `ui` is skipped:
    /// a close request must never pass without the unsaved-changes check.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_close(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.shortcuts(ui);
        self.start_update_check(ui.ctx());
        self.poll_updates();
        if !matches!(self.update, UpdateState::Idle | UpdateState::Hidden) {
            egui::Panel::top("update_bar").show(ui, |ui| {
                ui.add_space(4.0);
                self.update_bar(ui);
                ui.add_space(4.0);
            });
        }
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("hints").show(ui, |ui| {
            ui.horizontal(|ui| {
                for hint in [
                    "Click: punch / clear",
                    "Drag: paint",
                    "Right-click a row: insert / delete row",
                    "Wheel: zoom",
                    "Middle-drag: pan, double-click: reset",
                ] {
                    ui.label(RichText::new(hint).small().weak());
                    ui.add_space(12.0);
                }
            });
        });
        egui::Panel::left("side_panel")
            .resizable(false)
            .exact_size(270.0)
            .show(ui, |ui| self.side_panel(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
        let ctx = ui.ctx().clone();
        self.settings_window(&ctx);
        self.pdf_window(&ctx);
        self.import_window(&ctx);
        self.handle_drops(&ctx);
        self.confirm_window(&ctx);
        self.persist_settings(ui);
        self.update_title(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart_file::tests::chart;
    use eframe::egui::{Event, Pos2, RawInput, Rect};

    /// Runs one headless frame with the rows field and returns its rect.
    fn frame(
        ctx: &egui::Context,
        events: Vec<Event>,
        rows: &mut usize,
        seen: &mut Vec<usize>,
    ) -> Rect {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))),
            events,
            ..Default::default()
        };
        let mut rect = Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| {
            rect = rows_field(ui, rows, 53).rect;
        });
        output.textures_delta.clear();
        seen.push(*rows);
        rect
    }

    #[test]
    fn typing_two_digits_does_not_cut_rows() {
        let ctx = egui::Context::default();
        let (mut rows, mut seen) = (24, Vec::new());
        let rect = frame(&ctx, vec![], &mut rows, &mut seen);
        let pos = rect.center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(
            &ctx,
            vec![Event::PointerMoved(pos), button(true)],
            &mut rows,
            &mut seen,
        );
        frame(&ctx, vec![button(false)], &mut rows, &mut seen);
        frame(&ctx, vec![], &mut rows, &mut seen);
        frame(&ctx, vec![Event::Text("3".into())], &mut rows, &mut seen);
        frame(&ctx, vec![Event::Text("0".into())], &mut rows, &mut seen);
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, vec![enter], &mut rows, &mut seen);
        frame(&ctx, vec![], &mut rows, &mut seen);
        assert_eq!(rows, 30, "values per frame: {seen:?}");
        assert!(
            seen.iter().all(|&r| r >= 24),
            "rows were cut while typing: {seen:?}"
        );
    }

    /// Runs one headless frame: the app's shortcuts, then a text field.
    fn shortcut_frame(
        ctx: &egui::Context,
        app: &mut PunchCardApp,
        text: &mut String,
        events: Vec<Event>,
        focus: bool,
    ) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            app.shortcuts(ui);
            let response = ui.add(egui::TextEdit::multiline(text));
            if focus {
                response.request_focus();
            }
        });
        output.textures_delta.clear();
    }

    fn ctrl_z() -> Event {
        Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }
    }

    #[test]
    fn ctrl_z_in_a_text_field_does_not_undo_the_pattern() {
        let ctx = egui::Context::default();
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(0, 0, true));
        let mut text = String::from("notes");
        shortcut_frame(&ctx, &mut app, &mut text, vec![], true);
        shortcut_frame(&ctx, &mut app, &mut text, vec![], false);
        shortcut_frame(&ctx, &mut app, &mut text, vec![ctrl_z()], false);
        assert!(
            app.pattern.get(0, 0),
            "Ctrl+Z in the notes undid the pattern"
        );
    }

    #[test]
    fn ctrl_z_without_text_focus_undoes_the_pattern() {
        let ctx = egui::Context::default();
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(0, 0, true));
        let mut text = String::new();
        shortcut_frame(&ctx, &mut app, &mut text, vec![ctrl_z()], false);
        assert!(!app.pattern.get(0, 0));
    }

    /// Runs one headless frame of the side panel. Gives the centre of the text `label`.
    fn side_panel_frame(
        ctx: &egui::Context,
        app: &mut PunchCardApp,
        label: &str,
        events: Vec<Event>,
    ) -> Option<Pos2> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 800.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.side_panel(ui));
        output.textures_delta.clear();
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    }

    #[test]
    fn invert_button_inverts_the_pattern_as_one_undo_step() {
        let ctx = egui::Context::default();
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(0, 0, true));
        let before = app.pattern.clone();
        side_panel_frame(&ctx, &mut app, "Invert", vec![]);
        let pos = side_panel_frame(&ctx, &mut app, "Invert", vec![]).expect("no Invert button");
        for pressed in [true, false] {
            let click = Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            side_panel_frame(
                &ctx,
                &mut app,
                "Invert",
                vec![Event::PointerMoved(pos), click],
            );
        }
        assert!(!app.pattern.get(0, 0) && app.pattern.get(0, 1));
        app.undo();
        assert_eq!(app.pattern, before);
    }

    fn some_update() -> Update {
        Update {
            version: semver::Version::new(0, 2, 0),
            html_url: "https://example.invalid/release".into(),
            binary_url: String::new(),
            checksum_url: String::new(),
        }
    }

    fn channel_with<T>(value: T) -> std::sync::mpsc::Receiver<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(value).unwrap();
        rx
    }

    #[test]
    fn failed_check_shows_nothing() {
        let mut app = PunchCardApp::new(None);
        app.check_rx = Some(channel_with(Err("offline".to_string())));
        app.poll_updates();
        assert_eq!(app.update, UpdateState::Idle);
        app.check_rx = Some(channel_with(Ok(None)));
        app.poll_updates();
        assert_eq!(app.update, UpdateState::Idle);
    }

    #[test]
    fn found_update_is_offered_and_install_result_is_shown() {
        let mut app = PunchCardApp::new(None);
        app.check_rx = Some(channel_with(Ok(Some(some_update()))));
        app.poll_updates();
        assert_eq!(app.update, UpdateState::Available(some_update()));

        app.update = UpdateState::Installing(some_update());
        app.install_rx = Some(channel_with(Ok(())));
        app.poll_updates();
        assert_eq!(
            app.update,
            UpdateState::Installed(semver::Version::new(0, 2, 0))
        );

        app.update = UpdateState::Installing(some_update());
        app.install_rx = Some(channel_with(Err("checksum does not match".to_string())));
        app.poll_updates();
        assert_eq!(
            app.update,
            UpdateState::Failed {
                reason: "checksum does not match".into(),
                html_url: "https://example.invalid/release".into(),
            }
        );
    }

    const EXAMPLE: &[u8] = include_bytes!("../testdata/example.chart");

    /// Writes `bytes` as `name` in a new temp folder.
    fn temp_file(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    #[test]
    fn importing_a_chart_gives_no_file_to_save_to() {
        let (_dir, path) = temp_file("example.chart", EXAMPLE);
        let mut app = PunchCardApp::new(None);
        app.import_path(path.clone());
        assert_eq!(app.import, None);
        assert_eq!(app.pattern.len(), 14);
        assert!(app.pattern.get(0, 0) && !app.pattern.get(0, 2));
        // Save must not write the text format into the binary .chart file.
        assert_eq!(app.file_path, None);
        assert_eq!(app.file_stem().as_deref(), Some("example"));
        assert!(app.status.as_deref().unwrap().contains("Imported"));
        assert_eq!(std::fs::read(&path).unwrap(), EXAMPLE);
    }

    #[test]
    fn opening_a_text_pattern_after_an_import_uses_the_text_file_name() {
        let (_dir, chart) = temp_file("example.chart", EXAMPLE);
        let (_dir2, text) = temp_file(
            "other.txt",
            format_pattern(&Pattern::new(12), "").as_bytes(),
        );
        let mut app = PunchCardApp::new(None);
        app.import_path(chart.clone());
        app.open_path(text.clone());
        assert_eq!(app.file_path, Some(text));
        assert_eq!(app.file_stem().as_deref(), Some("other"));
        app.import_path(chart);
        app.new_pattern();
        assert_eq!(app.file_stem(), None);
    }

    #[test]
    fn a_bad_chart_gives_a_message_and_keeps_the_pattern() {
        for bytes in [&b"no chart"[..], &chart(14, &[1; 14 * 12])] {
            let (_dir, path) = temp_file("bad.chart", bytes);
            let mut app = PunchCardApp::new(None);
            app.pattern.set(0, 0, true);
            app.import_path(path);
            assert!(app.pattern.get(0, 0) && !app.pattern.get(0, 1));
            assert_eq!(app.import, None);
            assert!(app.status.as_deref().unwrap().starts_with("Cannot import"));
        }
    }

    #[test]
    fn a_narrow_chart_is_imported_only_after_the_user_agrees() {
        let (_dir, path) = temp_file("narrow.chart", &chart(8, &[1; 8 * 12]));
        let mut app = PunchCardApp::new(None);
        app.import_path(path.clone());
        assert!(matches!(app.import, Some(ImportDialog::Narrow { .. })));
        assert!(!app.pattern.get(0, 11));
        app.cancel_import();
        assert_eq!(app.import, None);
        assert!(!app.pattern.get(0, 11));

        app.import_path(path);
        app.fill_narrow_chart();
        assert_eq!(app.import, None);
        assert!(!app.pattern.get(0, 3) && app.pattern.get(0, 4) && app.pattern.get(0, 11));
        assert_eq!(app.file_stem().as_deref(), Some("narrow"));
    }

    #[test]
    fn a_long_chart_offers_the_sheets_where_it_fits() {
        // 60 rows + 4 loop rows: too long for the default A4 sheet.
        let (_dir, path) = temp_file("long.chart", &chart(12, &[1; 12 * 60]));
        let mut app = PunchCardApp::new(None);
        app.import_path(path);
        // The rows are never cut: the pattern is loaded, export stays off until the sheet fits.
        assert_eq!(app.pattern.len(), 60);
        assert!(!app.can_export());
        let Some(ImportDialog::TooLong { sheets }) = app.import.clone() else {
            panic!("no sheet dialog: {:?}", app.import);
        };
        assert!(sheets.iter().any(|s| s.name == "A3"));
        assert!(!sheets.iter().any(|s| s.name == "A4"));
        app.choose_sheet("A3");
        assert_eq!(app.settings.sheet, "A3");
        assert_eq!(app.import, None);
        assert!(app.can_export());
    }

    #[test]
    fn a_chart_too_long_for_every_sheet_is_kept_with_export_off() {
        let (_dir, path) = temp_file("huge.chart", &chart(12, &[0; 12 * 500]));
        let mut app = PunchCardApp::new(None);
        app.import_path(path);
        assert_eq!(app.pattern.len(), 500);
        assert_eq!(
            app.import,
            Some(ImportDialog::TooLong { sheets: Vec::new() })
        );
        app.cancel_import();
        assert_eq!(app.settings.sheet, "A4");
        assert!(!app.can_export());
    }

    #[test]
    fn older_card_files_beyond_this_export_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("scarf.dxf");
        for n in 1..=4 {
            std::fs::write(dir.path().join(format!("scarf-{n}.dxf")), "").unwrap();
        }
        let name = |n: usize| dir.path().join(format!("scarf-{n}.dxf"));
        assert_eq!(stale_card_files(&chosen, 3), vec![name(4)]);
        assert_eq!(stale_card_files(&chosen, 4), Vec::<PathBuf>::new());
        // One card writes scarf.dxf: all numbered files are from an older export.
        assert_eq!(
            stale_card_files(&chosen, 1),
            (1..=4).map(name).collect::<Vec<_>>()
        );
    }

    #[test]
    fn card_file_paths_number_files_only_for_several_cards() {
        let chosen = std::path::Path::new("/x/scarf.dxf");
        assert_eq!(
            card_file_paths(chosen, 1),
            vec![PathBuf::from("/x/scarf.dxf")]
        );
        assert_eq!(
            card_file_paths(chosen, 3),
            ["/x/scarf-1.dxf", "/x/scarf-2.dxf", "/x/scarf-3.dxf"]
                .map(PathBuf::from)
                .to_vec()
        );
    }

    /// An app on A4 with "split into cards" on and a 120-row pattern.
    fn split_app() -> PunchCardApp {
        let mut app = PunchCardApp::new(None);
        app.settings.split_cards = true;
        app.change(|p| p.resize(120, SPLIT_ROW_LIMIT));
        app
    }

    #[test]
    fn split_on_lifts_the_limit_and_exports_several_cards() {
        let app = split_app();
        assert_eq!(app.pattern.len(), 120);
        assert_eq!(app.row_limit(), SPLIT_ROW_LIMIT);
        assert!(app.can_export());
        let lengths: Vec<usize> = app.export_cards().iter().map(|c| c.rows.len()).collect();
        assert_eq!(lengths, vec![57, 57, 18]);
    }

    #[test]
    fn split_off_with_a_long_pattern_keeps_rows_and_blocks_export() {
        let mut app = split_app();
        app.settings.split_cards = false;
        assert_eq!(app.pattern.len(), 120);
        assert!(!app.can_export());
        assert!(app.card_ranges().is_err());
    }

    #[test]
    fn split_on_with_a_short_pattern_is_one_card() {
        let mut app = PunchCardApp::new(None);
        app.settings.split_cards = true;
        assert_eq!(app.card_ranges(), Ok(vec![0..DEFAULT_PATTERN_ROWS]));
    }

    #[test]
    fn test_positions_fill_every_card() {
        let mut app = split_app();
        app.test_all_positions = true;
        let cards = app.export_cards();
        assert_eq!(cards.len(), 3);
        assert!(
            cards
                .iter()
                .all(|c| c.rows.iter().all(|r| *r == [true; COLUMNS]))
        );
    }

    #[test]
    fn a_long_chart_with_split_on_opens_without_a_dialog() {
        let (_dir, path) = temp_file("long.chart", &chart(12, &[1; 12 * 60]));
        let mut app = PunchCardApp::new(None);
        app.settings.split_cards = true;
        app.import_path(path);
        assert_eq!(app.pattern.len(), 60);
        assert_eq!(app.import, None);
        assert!(app.can_export());
    }

    #[test]
    fn the_split_button_turns_split_on() {
        let (_dir, path) = temp_file("long.chart", &chart(12, &[1; 12 * 60]));
        let mut app = PunchCardApp::new(None);
        app.import_path(path);
        assert!(matches!(app.import, Some(ImportDialog::TooLong { .. })));
        app.import_action(ImportAction::Split);
        assert!(app.settings.split_cards);
        assert_eq!(app.import, None);
        assert!(app.can_export());
    }

    fn pattern_file(dir: &tempfile::TempDir, name: &str, punched: bool) -> PathBuf {
        let mut p = Pattern::new(12);
        p.set(0, 0, punched);
        let path = dir.path().join(name);
        std::fs::write(&path, format_pattern(&p, "")).unwrap();
        path
    }

    #[test]
    fn changes_are_tracked_against_the_last_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = PunchCardApp::new(None);
        assert!(!app.is_dirty(), "a new card has nothing to save");
        app.change(|p| p.set(0, 0, true));
        assert!(app.is_dirty());
        app.undo();
        assert!(!app.is_dirty(), "undo back to the saved state");
        app.notes = "yarn".into();
        assert!(app.is_dirty(), "notes count too");
        app.write_pattern(dir.path().join("a.punch"));
        assert!(!app.is_dirty(), "saved");
    }

    #[test]
    fn open_and_new_are_clean_import_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = PunchCardApp::new(None);
        app.open_path(pattern_file(&dir, "a.punch", true));
        assert!(!app.is_dirty());
        app.change(|p| p.set(1, 1, true));
        app.new_pattern();
        assert!(!app.is_dirty());
        let (_d, chart) = temp_file("example.chart", EXAMPLE);
        app.import_path(chart);
        assert!(app.is_dirty(), "an import is unsaved work");
    }

    #[test]
    fn without_changes_a_file_opens_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = PunchCardApp::new(None);
        app.request(PendingAction::Open(Some(pattern_file(
            &dir, "b.punch", true,
        ))));
        assert_eq!(app.confirm, None);
        assert!(app.pattern.get(0, 0));
    }

    #[test]
    fn with_changes_the_app_asks_first() {
        let dir = tempfile::tempdir().unwrap();
        let other = pattern_file(&dir, "b.punch", false);
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(5, 5, true));
        app.request(PendingAction::Open(Some(other.clone())));
        assert_eq!(app.confirm, Some(PendingAction::Open(Some(other))));
        assert!(app.pattern.get(5, 5), "nothing replaced before the answer");
    }

    #[test]
    fn dont_save_replaces_and_cancel_keeps() {
        let dir = tempfile::tempdir().unwrap();
        let other = pattern_file(&dir, "b.punch", true);
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(5, 5, true));
        app.request(PendingAction::Open(Some(other.clone())));
        app.answer(ConfirmAnswer::Cancel);
        assert_eq!(app.confirm, None);
        assert!(app.pattern.get(5, 5) && !app.pattern.get(0, 0));
        app.request(PendingAction::Open(Some(other)));
        app.answer(ConfirmAnswer::DontSave);
        assert_eq!(app.confirm, None);
        assert!(!app.pattern.get(5, 5) && app.pattern.get(0, 0));
    }

    #[test]
    fn save_writes_the_changes_then_continues() {
        let dir = tempfile::tempdir().unwrap();
        let mine = pattern_file(&dir, "mine.punch", false);
        let mut app = PunchCardApp::new(None);
        app.open_path(mine.clone());
        app.change(|p| p.set(5, 5, true));
        app.request(PendingAction::New);
        app.answer(ConfirmAnswer::Save);
        let saved = parse_pattern(&std::fs::read_to_string(&mine).unwrap()).unwrap();
        assert!(saved.pattern.get(5, 5), "changes saved to the open file");
        assert!(!app.pattern.get(5, 5), "then New ran");
        assert_eq!(app.file_path, None);
    }

    #[test]
    fn closing_with_changes_asks_and_dont_save_allows_it() {
        let mut app = PunchCardApp::new(None);
        app.request(PendingAction::Close);
        assert!(app.allow_close, "nothing to lose: close at once");
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(5, 5, true));
        app.request(PendingAction::Close);
        assert!(!app.allow_close);
        assert_eq!(app.confirm, Some(PendingAction::Close));
        app.answer(ConfirmAnswer::DontSave);
        assert!(app.allow_close);
    }

    #[test]
    fn dropped_files_open_or_import_by_extension() {
        let path = |p: &str| PathBuf::from(p);
        assert_eq!(
            drop_action(&path("/x/a.punch")),
            Ok(PendingAction::Open(Some(path("/x/a.punch"))))
        );
        assert_eq!(
            drop_action(&path("/x/A.PUNCH")),
            Ok(PendingAction::Open(Some(path("/x/A.PUNCH"))))
        );
        assert_eq!(
            drop_action(&path("/x/old.txt")),
            Ok(PendingAction::Open(Some(path("/x/old.txt"))))
        );
        assert_eq!(
            drop_action(&path("/x/s.chart")),
            Ok(PendingAction::Import(Some(path("/x/s.chart"))))
        );
        let err = drop_action(&path("/x/photo.png")).unwrap_err();
        assert!(err.contains("photo.png"), "{err}");
        assert!(drop_action(&path("/x/noext")).is_err());
    }

    #[test]
    fn a_file_from_the_command_line_opens_at_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = pattern_file(&dir, "from-file-manager.punch", true);
        let mut app = PunchCardApp::new(None);
        app.open_file(file.clone());
        assert_eq!(app.file_path, Some(file));
        assert!(app.pattern.get(0, 0));
        let mut app = PunchCardApp::new(None);
        app.open_file(PathBuf::from("/x/photo.png"));
        assert!(app.status.as_deref().unwrap().contains("photo.png"));
    }

    /// Runs one headless frame in which the window manager asks to close the window.
    fn close_frame(app: &mut PunchCardApp, minimized: bool) -> Vec<egui::ViewportCommand> {
        let ctx = egui::Context::default();
        let mut input = RawInput::default();
        input.viewports.insert(
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                events: vec![egui::ViewportEvent::Close],
                minimized: Some(minimized),
                ..Default::default()
            },
        );
        let mut output = ctx.run_ui(input, |ui| app.handle_close(ui.ctx()));
        output.textures_delta.clear();
        output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    }

    #[test]
    fn close_with_changes_is_cancelled_and_asks() {
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(5, 5, true));
        let commands = close_frame(&mut app, false);
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert_eq!(app.confirm, Some(PendingAction::Close));
    }

    #[test]
    fn close_without_changes_goes_ahead() {
        let mut app = PunchCardApp::new(None);
        let commands = close_frame(&mut app, false);
        assert!(!commands.contains(&egui::ViewportCommand::CancelClose));
    }

    #[test]
    fn close_of_a_minimized_window_with_changes_shows_the_window() {
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(5, 5, true));
        let commands = close_frame(&mut app, true);
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(commands.contains(&egui::ViewportCommand::Minimized(false)));
        assert!(commands.contains(&egui::ViewportCommand::Focus));
    }

    #[test]
    fn a_failed_save_keeps_the_work_and_stops_the_action() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = PunchCardApp::new(None);
        app.change(|p| p.set(5, 5, true));
        let missing = dir.path().join("no-such-dir").join("x.punch");
        app.file_path = Some(missing.clone());
        app.request(PendingAction::New);
        app.answer(ConfirmAnswer::Save);
        assert!(app.pattern.get(5, 5), "New did not run");
        assert!(app.is_dirty());
        assert_eq!(app.file_path, Some(missing));
        assert_eq!(app.confirm, None);
        assert!(app.status.as_deref().unwrap().contains("Cannot save"));
    }

    #[test]
    fn save_as_detects_an_existing_file_behind_the_added_extension() {
        let dir = tempfile::tempdir().unwrap();
        let existing = pattern_file(&dir, "heart.punch", true);
        assert_eq!(
            overwrite_conflict(&dir.path().join("heart")),
            Some(existing.clone())
        );
        // The dialog itself asked about the exact name, or the name is new.
        assert_eq!(overwrite_conflict(&existing), None);
        assert_eq!(overwrite_conflict(&dir.path().join("star")), None);
    }
}
