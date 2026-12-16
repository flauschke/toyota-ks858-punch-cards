//! The main window: top bar, side panel, card canvas and settings window.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use eframe::egui::{
    self, Color32, Key, KeyboardShortcut, Modifiers, PointerButton, RichText, Vec2,
};

use crate::canvas::{cell_at, cells_on_segment, draw_card};
use crate::chart_file::parse_chart;
use crate::dxf_writer::{DxfOptions, write_dxf};
use crate::geometry::{
    COLUMNS, CardDimensions, DEFAULT_PATTERN_ROWS, MIN_PATTERN_ROWS, card_length,
};
use crate::history::History;
use crate::pattern::{Pattern, Row, format_pattern, parse_pattern};
use crate::pdf_writer::{PdfInfo, check_pdf_layout, utc_date_today, write_pdf};
use crate::settings::{AppSettings, load_from, save_to};
use crate::sheet::{SHEET_FORMATS, max_pattern_rows, max_total_rows, row_status, sheet_by_name};
use crate::updater::{self, Update};

const APP_NAME: &str = "KS858 Punch Card Designer";
const ERROR_COLOR: Color32 = Color32::from_rgb(0xff, 0x7b, 0x72);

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

pub struct PunchCardApp {
    settings: AppSettings,
    saved_settings: AppSettings,
    settings_path: Option<PathBuf>,
    pattern: Pattern,
    history: History,
    file_path: Option<PathBuf>,
    /// File name (without extension) of an imported `.chart` file. Used for the default
    /// file names while `file_path` is `None`.
    import_stem: Option<String>,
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
            import_stem: None,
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

    /// Most card rows on the selected sheet (`None`: card does not fit or bad dimensions).
    fn max_total(&self) -> Option<usize> {
        let sheet = sheet_by_name(&self.settings.sheet);
        max_total_rows(&sheet, self.settings.margin, &self.settings.dimensions)
    }

    /// Most pattern rows the user may add up to (never below the current count,
    /// so a pattern that is too long for the sheet is not cut by a widget).
    fn row_limit(&self) -> usize {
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

    fn can_export(&self) -> bool {
        let status = row_status(
            self.pattern.len(),
            self.settings.loop_rows,
            self.max_total(),
        );
        status.fits && self.settings.dimensions.validate().is_ok()
    }

    fn new_pattern(&mut self) {
        self.change(|p| *p = Pattern::new(DEFAULT_PATTERN_ROWS));
        self.notes.clear();
        self.file_path = None;
        self.import_stem = None;
        self.status = None;
    }

    fn open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Pattern or chart", &["txt", "chart"])
            .pick_file()
        {
            self.open_path(path);
        }
    }

    /// Opens a pattern file. A `.chart` file is imported: it gets no `file_path`, so that
    /// Save asks for a new file and does not write over the chart.
    fn open_path(&mut self, path: PathBuf) {
        let is_chart = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("chart"));
        let result = if is_chart {
            std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| parse_chart(&bytes))
        } else {
            std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| parse_pattern(&text))
        };
        let parsed = match result {
            Ok(parsed) => parsed,
            Err(e) => {
                self.status = Some(format!("Cannot open {}: {e}", path.display()));
                return;
            }
        };
        self.change(|p| *p = parsed.pattern);
        self.notes = parsed.notes;
        let mut status = Vec::new();
        if is_chart {
            status.push(format!(
                "Imported {}. Save it as a pattern file (.txt).",
                path.display()
            ));
            self.import_stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
            self.file_path = None;
        } else {
            self.import_stem = None;
            self.file_path = Some(path);
        }
        if parsed.padded {
            status.push("Pattern had fewer than 12 rows: empty rows added.".to_string());
        }
        self.status = (!status.is_empty()).then(|| status.join(" "));
    }

    fn save(&mut self) {
        match self.file_path.clone() {
            Some(path) => self.write_pattern(path),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) {
        let name = self.file_stem().unwrap_or_else(|| "pattern".into()) + ".txt";
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Pattern", &["txt"])
            .set_file_name(name)
            .save_file()
        {
            self.write_pattern(path);
        }
    }

    fn write_pattern(&mut self, path: PathBuf) {
        match std::fs::write(&path, format_pattern(&self.pattern, &self.notes)) {
            Ok(()) => {
                self.status = Some(format!("Saved {}", path.display()));
                self.file_path = Some(path);
            }
            Err(e) => self.status = Some(format!("Cannot save {}: {e}", path.display())),
        }
    }

    /// The rows that go into an export: card rows, or all positions for the test option.
    fn export_rows(&self) -> Vec<Row> {
        let mut rows = self.pattern.card_rows(self.settings.loop_rows);
        if self.test_all_positions {
            rows.fill([true; COLUMNS]);
        }
        rows
    }

    fn export_dxf(&mut self) {
        if !self.can_export() {
            return;
        }
        let name = self.file_stem().unwrap_or_else(|| "punch-card".into()) + ".dxf";
        let Some(path) = rfd::FileDialog::new()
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
        let text = write_dxf(
            &self.settings.dimensions,
            &self.export_rows(),
            &sheet,
            options,
        );
        self.status = Some(match std::fs::write(&path, text) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(e) => format!("Cannot export {}: {e}", path.display()),
        });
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
            &self.export_rows(),
            self.pattern.len(),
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
                self.new_pattern();
            }
            if ui.button("Open…").clicked() {
                self.open();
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
        ui.label(
            RichText::new(format!(
                "{MIN_PATTERN_ROWS} … {} on this sheet",
                self.row_limit()
            ))
            .small()
            .weak(),
        );
        ui.add_space(4.0);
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
        let max_text = status.max_total.map_or("–".to_string(), |m| m.to_string());
        ui.horizontal(|ui| {
            ui.label("Rows on card");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = RichText::new(format!("{} / {max_text} max", status.total)).strong();
                ui.label(if status.fits {
                    text
                } else {
                    text.color(ERROR_COLOR)
                });
            });
        });
        if !status.fits {
            ui.label(
                RichText::new(
                    "Does not fit on the sheet. Remove rows or pick a larger sheet. Export is disabled.",
                )
                .color(ERROR_COLOR),
            );
        }
        ui.horizontal(|ui| {
            ui.label("Card length");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let length = card_length(&self.settings.dimensions, status.total);
                ui.label(RichText::new(format!("{length:.1} mm")).strong());
            });
        });

        ui.separator();
        if ui.button("Clear all").clicked() {
            self.change(Pattern::clear);
        }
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
        let (out, view) = draw_card(
            ui,
            &dims,
            self.pattern.rows(),
            &card_rows,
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
            });
        self.settings_open = open;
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
        let title = format!("{APP_NAME} — {name}");
        if title != self.shown_title {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.shown_title = title;
        }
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
        self.persist_settings(ui);
        self.update_title(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn opening_a_chart_imports_it_without_a_file_to_save_to() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("example.chart");
        std::fs::write(&path, include_bytes!("../testdata/example.chart")).unwrap();
        let mut app = PunchCardApp::new(None);
        app.open_path(path.clone());
        assert_eq!(app.pattern.len(), 14);
        assert!(app.pattern.get(0, 0) && !app.pattern.get(0, 2));
        // Save must not write the text format into the binary .chart file.
        assert_eq!(app.file_path, None);
        assert_eq!(app.file_stem().as_deref(), Some("example"));
        assert!(app.status.as_deref().unwrap().contains("Imported"));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            include_bytes!("../testdata/example.chart")
        );
    }

    #[test]
    fn opening_a_text_pattern_after_a_chart_uses_the_text_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let chart = dir.path().join("example.chart");
        std::fs::write(&chart, include_bytes!("../testdata/example.chart")).unwrap();
        let text = dir.path().join("other.txt");
        std::fs::write(&text, format_pattern(&Pattern::new(12), "")).unwrap();
        let mut app = PunchCardApp::new(None);
        app.open_path(chart);
        app.open_path(text.clone());
        assert_eq!(app.file_path, Some(text));
        assert_eq!(app.file_stem().as_deref(), Some("other"));
        app.open_path(dir.path().join("example.chart"));
        app.new_pattern();
        assert_eq!(app.file_stem(), None);
    }

    #[test]
    fn a_bad_chart_gives_a_message_and_keeps_the_pattern() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.chart");
        std::fs::write(&path, b"no chart").unwrap();
        let mut app = PunchCardApp::new(None);
        app.pattern.set(0, 0, true);
        app.open_path(path);
        assert!(app.pattern.get(0, 0));
        assert!(app.status.as_deref().unwrap().starts_with("Cannot open"));
    }
}
