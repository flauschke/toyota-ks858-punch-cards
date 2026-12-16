use std::path::PathBuf;

use eframe::egui;
use knitting_punch_cards::app::PunchCardApp;
use knitting_punch_cards::desktop::APP_ID;
use knitting_punch_cards::settings::default_path;

fn main() -> eframe::Result {
    // A file manager passes the double-clicked file as the first argument.
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 800.0])
            // Links the window to the menu entry (StartupWMClass) on Wayland and X11.
            .with_app_id(APP_ID),
        ..Default::default()
    };
    eframe::run_native(
        "KS858 Punch Card Designer",
        options,
        Box::new(move |_cc| {
            let mut app = PunchCardApp::new(default_path());
            if let Some(file) = file {
                app.open_file(file);
            }
            Ok(Box::new(app))
        }),
    )
}
