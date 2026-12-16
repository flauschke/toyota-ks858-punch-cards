//! App settings, saved as TOML in the user config directory.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::geometry::CardDimensions;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub dimensions: CardDimensions,
    /// Name of a sheet in `SHEET_FORMATS`.
    pub sheet: String,
    pub margin: f64,
    pub loop_rows: bool,
    /// Split a pattern that is too long for the sheet into several cards.
    pub split_cards: bool,
    pub holes_as_polygons: bool,
    /// Ask GitHub for a newer release at launch (release builds only).
    pub check_updates: bool,
    /// In a Wayland session, run through XWayland (X11): only X11 gives drag and drop.
    /// Read at start.
    pub use_x11: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dimensions: CardDimensions::default(),
            sheet: "A4".into(),
            margin: 5.0,
            loop_rows: true,
            split_cards: false,
            holes_as_polygons: false,
            check_updates: true,
            use_x11: true,
        }
    }
}

/// `~/.config/knitting-punch-cards/settings.toml` on Linux.
pub fn default_path() -> Option<PathBuf> {
    Some(
        ProjectDirs::from("", "", "knitting-punch-cards")?
            .config_dir()
            .join("settings.toml"),
    )
}

/// Reads the settings file key by key: a missing or bad value takes its default,
/// the good values are kept. The strings describe each value that was not used.
/// When there is a problem, the file is copied to `<name>.bak` first, because the
/// app writes the settings back on the next change.
pub fn load_from(path: &Path) -> (AppSettings, Vec<String>) {
    let defaults = AppSettings::default();
    let Ok(text) = std::fs::read_to_string(path) else {
        return (defaults, vec![]);
    };
    let mut warnings = Vec::new();
    let settings = match text.parse::<Table>() {
        Ok(user) => {
            let mut merged = Table::try_from(&defaults).expect("default settings serialize");
            merge(&mut merged, &user, "", &mut warnings);
            merged.try_into().unwrap_or_else(|e| {
                warnings.push(format!("settings ignored: {e}"));
                defaults
            })
        }
        Err(e) => {
            warnings.push(format!(
                "settings file is not valid TOML, defaults used: {e}"
            ));
            defaults
        }
    };
    if !warnings.is_empty() {
        let mut backup = path.as_os_str().to_owned();
        backup.push(".bak");
        if let Err(e) = std::fs::copy(path, &backup) {
            warnings.push(format!("cannot back up the settings file: {e}"));
        }
    }
    (settings, warnings)
}

/// Copies each value of `user` into `base` when `base` has that key with the same
/// type (an integer is accepted for a float). Unknown keys are ignored.
fn merge(base: &mut Table, user: &Table, prefix: &str, warnings: &mut Vec<String>) {
    for (key, value) in user {
        let name = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match (base.get_mut(key), value) {
            (Some(Value::Table(b)), Value::Table(u)) => merge(b, u, &name, warnings),
            (Some(Value::Float(b)), Value::Integer(i)) => *b = *i as f64,
            (Some(b), v)
                if !b.is_table() && std::mem::discriminant(b) == std::mem::discriminant(v) =>
            {
                *b = v.clone();
            }
            (Some(_), _) => warnings.push(format!("{name}: wrong type, default used")),
            (None, _) => {}
        }
    }
}

/// Writes the file; creates its directory if needed.
pub fn save_to(path: &Path, s: &AppSettings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string_pretty(s).map_err(std::io::Error::other)?;
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let s = AppSettings::default();
        assert_eq!(
            (s.sheet.as_str(), s.margin, s.loop_rows, s.holes_as_polygons),
            ("A4", 5.0, true, false)
        );
        assert_eq!(s.dimensions, CardDimensions::default());
    }

    #[test]
    fn round_trip_creates_dir() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/settings.toml");
        let s = AppSettings {
            margin: 8.0,
            dimensions: CardDimensions {
                row_pitch: 4.97,
                ..CardDimensions::default()
            },
            holes_as_polygons: true,
            ..AppSettings::default()
        };
        save_to(&path, &s).unwrap();
        assert_eq!(load_from(&path), (s, vec![]));
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "margin = 8.0\n[dimensions]\nrow_pitch = 4.97\n").unwrap();
        let (s, warnings) = load_from(&path);
        assert!(warnings.is_empty());
        assert_eq!(
            (s.margin, s.dimensions.row_pitch, s.dimensions.width),
            (8.0, 4.97, 142.0)
        );
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        assert_eq!(load_from(&path), (AppSettings::default(), vec![]));
    }

    #[test]
    fn one_bad_value_keeps_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let text = "margin = 8\nsheet = 3\n[dimensions]\nrow_pitch = 4.97\nwidth = \"x\"\n";
        std::fs::write(&path, text).unwrap();
        let (s, warnings) = load_from(&path);
        assert_eq!((s.margin, s.sheet.as_str()), (8.0, "A4"));
        assert_eq!((s.dimensions.row_pitch, s.dimensions.width), (4.97, 142.0));
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings.iter().any(|w| w.starts_with("sheet:")));
        assert!(warnings.iter().any(|w| w.starts_with("dimensions.width:")));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("settings.toml.bak")).unwrap(),
            text
        );
    }

    #[test]
    fn broken_syntax_gives_defaults_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "margin = 8.0\n{{{").unwrap();
        let (s, warnings) = load_from(&path);
        assert_eq!(s, AppSettings::default());
        assert_eq!(warnings.len(), 1);
        assert!(dir.path().join("settings.toml.bak").exists());
    }

    #[test]
    fn check_updates_defaults_to_on_and_round_trips() {
        assert!(AppSettings::default().check_updates);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = AppSettings {
            check_updates: false,
            ..Default::default()
        };
        save_to(&path, &s).unwrap();
        let (loaded, warnings) = load_from(&path);
        assert!(warnings.is_empty());
        assert!(!loaded.check_updates);
    }

    #[test]
    fn old_settings_file_without_the_key_checks_for_updates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "sheet = \"A3\"\n").unwrap();
        let (loaded, _) = load_from(&path);
        assert!(loaded.check_updates);
    }

    #[test]
    fn split_cards_defaults_to_off_and_round_trips() {
        assert!(!AppSettings::default().split_cards);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = AppSettings {
            split_cards: true,
            ..Default::default()
        };
        save_to(&path, &s).unwrap();
        let (loaded, warnings) = load_from(&path);
        assert!(warnings.is_empty());
        assert!(loaded.split_cards);
    }

    #[test]
    fn use_x11_defaults_to_on_and_round_trips() {
        assert!(AppSettings::default().use_x11);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = AppSettings {
            use_x11: false,
            ..Default::default()
        };
        save_to(&path, &s).unwrap();
        assert!(!load_from(&path).0.use_x11);
    }
}
