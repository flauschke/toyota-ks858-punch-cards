//! Desktop integration on Linux: menu entry, icon and the `.punch` file type, so that a
//! double-click on a `.punch` file opens the app. Writes only below the user's data directory
//! (`~/.local/share`). No egui here.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Name of the menu entry, the icon and the window's app ID.
pub const APP_ID: &str = "knitting-punch-cards";
/// MIME type of `.punch` pattern files.
pub const MIME_TYPE: &str = "application/x-knitting-punch-card";

const MIME_XML: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-knitting-punch-card">
    <comment>KS858 punch card pattern</comment>
    <sub-class-of type="text/plain"/>
    <icon name="knitting-punch-cards"/>
    <glob pattern="*.punch"/>
    <magic priority="50">
      <match type="string" offset="0" value="# KS858 punch card pattern"/>
    </magic>
  </mime-type>
</mime-info>
"##;

/// A punch card with notched ends, feed holes and a few punched holes.
const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
  <path d="M15 4 H49 L52 7 V12 H54 V52 H52 V57 L49 60 H15 L12 57 V52 H10 V12 H12 V7 Z" fill="#f4ead2" stroke="#8a7350" stroke-width="1.5" stroke-linejoin="round"/>
  <g fill="#8a7350">
    <circle cx="15" cy="16" r="1.3"/><circle cx="49" cy="16" r="1.3"/>
    <circle cx="15" cy="22.4" r="1.3"/><circle cx="49" cy="22.4" r="1.3"/>
    <circle cx="15" cy="28.8" r="1.3"/><circle cx="49" cy="28.8" r="1.3"/>
    <circle cx="15" cy="35.2" r="1.3"/><circle cx="49" cy="35.2" r="1.3"/>
    <circle cx="15" cy="41.6" r="1.3"/><circle cx="49" cy="41.6" r="1.3"/>
    <circle cx="15" cy="48" r="1.3"/><circle cx="49" cy="48" r="1.3"/>
  </g>
  <g fill="none" stroke="#c9b48a" stroke-width="0.8">
    <circle cx="28.7" cy="16" r="2.3"/><circle cx="35.4" cy="16" r="2.3"/>
    <circle cx="22" cy="22.4" r="2.3"/><circle cx="28.7" cy="22.4" r="2.3"/>
    <circle cx="28.7" cy="28.8" r="2.3"/><circle cx="42.1" cy="28.8" r="2.3"/>
    <circle cx="22" cy="35.2" r="2.3"/><circle cx="35.4" cy="35.2" r="2.3"/><circle cx="42.1" cy="35.2" r="2.3"/>
    <circle cx="35.4" cy="41.6" r="2.3"/>
    <circle cx="22" cy="48" r="2.3"/><circle cx="28.7" cy="48" r="2.3"/><circle cx="42.1" cy="48" r="2.3"/>
  </g>
  <g fill="#3b2f20">
    <circle cx="22" cy="16" r="2.3"/><circle cx="42.1" cy="16" r="2.3"/>
    <circle cx="35.4" cy="22.4" r="2.3"/><circle cx="42.1" cy="22.4" r="2.3"/>
    <circle cx="22" cy="28.8" r="2.3"/><circle cx="35.4" cy="28.8" r="2.3"/>
    <circle cx="28.7" cy="35.2" r="2.3"/>
    <circle cx="22" cy="41.6" r="2.3"/><circle cx="28.7" cy="41.6" r="2.3"/><circle cx="42.1" cy="41.6" r="2.3"/>
    <circle cx="35.4" cy="48" r="2.3"/>
  </g>
</svg>
"##;

/// `true` if the app should open its window through X11 (XWayland) instead of Wayland. Only in
/// a Wayland session with an X server, and only with the setting on: winit supports drag and
/// drop only on X11. Without an X server the app stays on Wayland, so it always starts.
pub fn force_x11(setting: bool, x_server: bool, wayland_session: bool) -> bool {
    setting && x_server && wayland_session
}

/// The user's data directory (`$XDG_DATA_HOME`, normally `~/.local/share`).
pub fn data_home() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.data_dir().to_path_buf())
}

/// Registers `exe` as the program for `.punch` files: writes the files, then asks the desktop
/// to reload them. Returns a message for the status line.
pub fn install(exe: &Path, data_home: &Path) -> Result<String, String> {
    write_files(exe, data_home)?;
    let mut message = format!(".punch files now open with {}.", exe.display());
    if let Some(note) = refresh(data_home) {
        message.push(' ');
        message.push_str(&note);
    }
    Ok(message)
}

/// Writes the MIME type, the menu entry and the icon below `data_home`. Replaces older copies.
fn write_files(exe: &Path, data_home: &Path) -> Result<(), String> {
    let entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=KS858 Punch Card Designer\n\
         Comment=Design punch cards for the Toyota KS858 knitting machine\n\
         Exec={exec}\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Graphics;\n\
         MimeType={MIME_TYPE};\n\
         StartupWMClass={APP_ID}\n",
        exec = exec_value(exe)
    );
    let files = [
        (format!("mime/packages/{APP_ID}.xml"), MIME_XML.to_string()),
        (format!("applications/{APP_ID}.desktop"), entry),
        (
            format!("icons/hicolor/scalable/apps/{APP_ID}.svg"),
            ICON_SVG.to_string(),
        ),
    ];
    for (relative, content) in files {
        let path = data_home.join(relative);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        fs::write(&path, content).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
}

/// The `Exec=` value: the program path in double quotes (desktop entry spec), then `%f`.
/// Inside the quotes `"`, `` ` ``, `$` and `\` get a backslash, and every backslash is doubled
/// again for the desktop file. `%` is doubled.
fn exec_value(exe: &Path) -> String {
    let mut quoted = String::from('"');
    for c in exe.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            '\\' => quoted.push_str(r"\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    format!("{quoted} %f")
}

/// Asks the desktop to read the new files. A missing tool is not an error: the desktop reads
/// the files at the next login. Returns a note for the user if a tool could not run.
fn refresh(data_home: &Path) -> Option<String> {
    let mime_dir = data_home.join("mime");
    let apps_dir = data_home.join("applications");
    let desktop_file = format!("{APP_ID}.desktop");
    let commands: [(&str, Vec<&OsStr>); 3] = [
        ("update-mime-database", vec![mime_dir.as_os_str()]),
        ("update-desktop-database", vec![apps_dir.as_os_str()]),
        (
            "xdg-mime",
            vec![
                OsStr::new("default"),
                OsStr::new(&desktop_file),
                OsStr::new(MIME_TYPE),
            ],
        ),
    ];
    let failed: Vec<&str> = commands
        .into_iter()
        .filter(|(program, args)| {
            !Command::new(program)
                .args(args)
                .output()
                .is_ok_and(|out| out.status.success())
        })
        .map(|(program, _)| program)
        .collect();
    (!failed.is_empty()).then(|| {
        format!(
            "Could not run {}: if double-click does not work yet, log out and in again.",
            failed.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_mime_type_menu_entry_and_icon() {
        let dir = tempfile::tempdir().unwrap();
        write_files(
            Path::new("/home/u/.local/bin/knitting-punch-cards"),
            dir.path(),
        )
        .unwrap();
        let read = |p: &str| std::fs::read_to_string(dir.path().join(p)).unwrap();

        let mime = read("mime/packages/knitting-punch-cards.xml");
        assert!(mime.contains(r#"<mime-type type="application/x-knitting-punch-card">"#));
        assert!(mime.contains(r#"<glob pattern="*.punch"/>"#));
        assert!(mime.contains(r##"value="# KS858 punch card pattern""##));
        assert!(mime.contains(r#"<sub-class-of type="text/plain"/>"#));

        let entry = read("applications/knitting-punch-cards.desktop");
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("\nExec=\"/home/u/.local/bin/knitting-punch-cards\" %f\n"));
        assert!(entry.contains("\nMimeType=application/x-knitting-punch-card;\n"));
        assert!(entry.contains("\nIcon=knitting-punch-cards\n"));
        assert!(entry.contains("\nStartupWMClass=knitting-punch-cards\n"));

        let icon = read("icons/hicolor/scalable/apps/knitting-punch-cards.svg");
        assert!(icon.starts_with("<svg"));
    }

    #[test]
    fn exec_path_is_quoted_and_escaped() {
        assert_eq!(
            exec_value(Path::new("/home/u/My Apps/kpc")),
            r#""/home/u/My Apps/kpc" %f"#
        );
        // `$` and `"` are escaped inside the quotes; the backslash is escaped again for the
        // desktop file; `%` is doubled.
        assert_eq!(
            exec_value(Path::new("/x/a$b\"c%d")),
            r#""/x/a\\$b\\"c%%d" %f"#
        );
    }

    #[test]
    fn existing_files_are_replaced() {
        let dir = tempfile::tempdir().unwrap();
        write_files(Path::new("/old/path"), dir.path()).unwrap();
        write_files(Path::new("/new/path"), dir.path()).unwrap();
        let entry =
            std::fs::read_to_string(dir.path().join("applications/knitting-punch-cards.desktop"))
                .unwrap();
        assert!(entry.contains("\"/new/path\"") && !entry.contains("/old/path"));
    }

    #[test]
    fn x11_only_on_wayland_with_an_x_server_and_the_setting_on() {
        // Wayland session with XWayland: the setting decides.
        assert!(force_x11(true, true, true));
        assert!(!force_x11(false, true, true));
        // No X server: Wayland, so the app still starts.
        assert!(!force_x11(true, false, true));
        // X11 session: winit uses X11 anyway.
        assert!(!force_x11(true, true, false));
    }
}
