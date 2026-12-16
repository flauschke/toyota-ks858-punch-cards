//! Plotter sheet formats and how many card rows fit on them.

use crate::geometry::{CardDimensions, LOOP_ROWS, MIN_PATTERN_ROWS};

/// A sheet in portrait orientation, size in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetFormat {
    pub name: &'static str,
    pub width: f64,
    pub height: f64,
}

const fn sheet(name: &'static str, width: f64, height: f64) -> SheetFormat {
    SheetFormat {
        name,
        width,
        height,
    }
}

/// Formats offered in the dropdown. The first one is the default.
pub const SHEET_FORMATS: [SheetFormat; 7] = [
    sheet("A4", 210.0, 297.0),
    sheet("A3", 297.0, 420.0),
    sheet("US Letter", 215.9, 279.4),
    sheet("US Legal", 215.9, 355.6),
    sheet("Tabloid / Ledger", 279.4, 431.8),
    sheet("Cutting mat 12 × 12 in", 304.8, 304.8),
    sheet("Cutting mat 12 × 24 in", 304.8, 609.6),
];

/// The format with this name; unknown names give A4.
pub fn sheet_by_name(name: &str) -> SheetFormat {
    SHEET_FORMATS
        .iter()
        .copied()
        .find(|s| s.name == name)
        .unwrap_or(SHEET_FORMATS[0])
}

/// Most card rows (pattern + loop) that fit on the sheet, with the card along the
/// long side. `None` if the dimensions are invalid, the card is too wide for the
/// sheet, or fewer than `MIN_PATTERN_ROWS` rows fit.
pub fn max_total_rows(sheet: &SheetFormat, margin: f64, d: &CardDimensions) -> Option<usize> {
    d.validate().ok()?;
    if margin.is_nan() || margin < 0.0 || sheet.width < d.width + 2.0 * margin {
        return None;
    }
    let free = sheet.height - 2.0 * margin - 2.0 * d.first_row_y;
    if free < 0.0 {
        return None;
    }
    // Small tolerance so that an exact fit is not lost to rounding.
    let rows = (free / d.row_pitch + 1e-9).floor() as usize + 1;
    (rows >= MIN_PATTERN_ROWS).then_some(rows)
}

/// Most pattern rows for a sheet that takes `max_total` card rows.
pub fn max_pattern_rows(max_total: usize, with_loop: bool) -> usize {
    if with_loop {
        max_total.saturating_sub(LOOP_ROWS)
    } else {
        max_total
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowStatus {
    pub total: usize,
    pub max_total: Option<usize>,
    pub fits: bool,
}

/// Card rows for the pattern and whether they fit on the sheet.
pub fn row_status(pattern_rows: usize, with_loop: bool, max_total: Option<usize>) -> RowStatus {
    let total = pattern_rows + if with_loop { LOOP_ROWS } else { 0 };
    RowStatus {
        total,
        max_total,
        fits: max_total.is_some_and(|max| total <= max),
    }
}

/// The sheet formats on which the pattern fits, in the order of `SHEET_FORMATS`.
pub fn sheets_that_fit(
    pattern_rows: usize,
    with_loop: bool,
    margin: f64,
    d: &CardDimensions,
) -> Vec<SheetFormat> {
    SHEET_FORMATS
        .into_iter()
        .filter(|sheet| row_status(pattern_rows, with_loop, max_total_rows(sheet, margin, d)).fits)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_is_default_and_first() {
        assert_eq!(
            SHEET_FORMATS[0],
            SheetFormat {
                name: "A4",
                width: 210.0,
                height: 297.0
            }
        );
        assert_eq!(sheet_by_name("nope").name, "A4");
    }

    #[test]
    fn max_rows_per_sheet() {
        let d = CardDimensions::default();
        assert_eq!(max_total_rows(&sheet_by_name("A4"), 5.0, &d), Some(57));
        assert_eq!(max_total_rows(&sheet_by_name("A3"), 5.0, &d), Some(81));
        assert_eq!(
            max_total_rows(&sheet_by_name("US Letter"), 5.0, &d),
            Some(53)
        );
        assert_eq!(
            max_total_rows(&sheet_by_name("Cutting mat 12 × 24 in"), 5.0, &d),
            Some(119)
        );
    }

    #[test]
    fn sheet_too_narrow_or_bad_dimensions() {
        let d = CardDimensions::default();
        assert_eq!(max_total_rows(&sheet_by_name("A4"), 40.0, &d), None);
        let bad = CardDimensions {
            row_pitch: 0.0,
            ..d
        };
        assert_eq!(max_total_rows(&sheet_by_name("A4"), 5.0, &bad), None);
    }

    #[test]
    fn pattern_row_limits() {
        assert_eq!(max_pattern_rows(57, true), 53);
        assert_eq!(max_pattern_rows(57, false), 57);
    }

    #[test]
    fn too_many_rows_after_sheet_change() {
        assert_eq!(
            row_status(53, true, Some(57)),
            RowStatus {
                total: 57,
                max_total: Some(57),
                fits: true
            }
        );
        assert_eq!(
            row_status(60, true, Some(57)),
            RowStatus {
                total: 64,
                max_total: Some(57),
                fits: false
            }
        );
        assert!(!row_status(24, false, None).fits);
    }

    #[test]
    fn sheets_that_fit_a_long_pattern() {
        let d = CardDimensions::default();
        // 60 pattern rows + 4 loop rows = 64 card rows: too long for A4 (57) and US Letter (53).
        let names: Vec<&str> = sheets_that_fit(60, true, 5.0, &d)
            .iter()
            .map(|s| s.name)
            .collect();
        assert!(!names.contains(&"A4") && !names.contains(&"US Letter"));
        assert!(names.contains(&"A3") && names.contains(&"Cutting mat 12 × 24 in"));
        for sheet in sheets_that_fit(60, true, 5.0, &d) {
            assert!(row_status(60, true, max_total_rows(&sheet, 5.0, &d)).fits);
        }
        // Without loop rows, 57 rows fit on A4.
        assert!(
            sheets_that_fit(57, false, 5.0, &d)
                .iter()
                .any(|s| s.name == "A4")
        );
        assert!(sheets_that_fit(500, true, 5.0, &d).is_empty());
    }
}
