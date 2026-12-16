//! App settings, saved as TOML in the user config directory.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::geometry::CardDimensions;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub dimensions: CardDimensions,
    /// Name of a sheet in `SHEET_FORMATS`.
    pub sheet: String,
    pub margin: f64,
    pub loop_rows: bool,
    pub holes_as_polygons: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dimensions: CardDimensions::default(),
            sheet: "A4".into(),
            margin: 5.0,
            loop_rows: true,
            holes_as_polygons: false,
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

/// Missing values take their defaults. A missing or unreadable file gives the defaults.
pub fn load_from(path: &Path) -> AppSettings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return AppSettings::default();
    };
    toml::from_str(&text).unwrap_or_else(|e| {
        eprintln!("settings file {} ignored: {e}", path.display());
        AppSettings::default()
    })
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
        assert_eq!(load_from(&path), s);
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "margin = 8.0\n[dimensions]\nrow_pitch = 4.97\n").unwrap();
        let s = load_from(&path);
        assert_eq!(
            (s.margin, s.dimensions.row_pitch, s.dimensions.width),
            (8.0, 4.97, 142.0)
        );
    }

    #[test]
    fn broken_or_missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        assert_eq!(load_from(&path), AppSettings::default());
        std::fs::write(&path, "margin = \"lots\"\n{{{").unwrap();
        assert_eq!(load_from(&path), AppSettings::default());
    }
}
