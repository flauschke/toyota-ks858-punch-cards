use eframe::egui;
use knitting_punch_cards::app::PunchCardApp;
use knitting_punch_cards::settings::default_path;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        "KS858 Punch Card Designer",
        options,
        Box::new(|_cc| Ok(Box::new(PunchCardApp::new(default_path())))),
    )
}
