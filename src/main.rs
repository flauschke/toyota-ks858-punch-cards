use std::path::PathBuf;

use eframe::egui;
use knitting_punch_cards::app::PunchCardApp;
use knitting_punch_cards::desktop::{APP_ID, force_x11};
use knitting_punch_cards::settings::{AppSettings, default_path, load_from};
use winit::platform::x11::EventLoopBuilderExtX11;

fn main() -> eframe::Result {
    // A file manager passes the double-clicked file as the first argument.
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    let settings_path = default_path();
    let use_x11 = settings_path
        .as_deref()
        .map_or(AppSettings::default().use_x11, |p| load_from(p).0.use_x11);
    let x11 = force_x11(
        use_x11,
        std::env::var_os("DISPLAY").is_some(),
        std::env::var_os("WAYLAND_DISPLAY").is_some(),
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 800.0])
            // Links the window to the menu entry (StartupWMClass) on Wayland and X11.
            .with_app_id(APP_ID),
        event_loop_builder: x11.then(|| -> eframe::EventLoopBuilderHook {
            Box::new(|builder| {
                builder.with_x11();
            })
        }),
        ..Default::default()
    };
    eframe::run_native(
        "KS858 Punch Card Designer",
        options,
        Box::new(move |_cc| {
            let mut app = PunchCardApp::new(settings_path);
            if let Some(file) = file {
                app.open_file(file);
            }
            Ok(Box::new(app))
        }),
    )
}
