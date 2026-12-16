//! Plotter sheet formats and how many card rows fit on them.

use std::ops::Range;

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

/// Splits a pattern into cards for a sheet that takes `max_total` card rows. Returns the
/// pattern rows (0-based ranges) of each card, in order.
///
/// Each card except the last ends with `LOOP_ROWS` joining rows (copies of the next card's
/// first rows), so it takes at most `max_total - LOOP_ROWS` pattern rows. The last card
/// keeps room for the loop rows only with `with_loop`. Every card gets at least
/// `MIN_PATTERN_ROWS` pattern rows. `Err` if that is not possible.
pub fn split_cards(
    pattern_rows: usize,
    max_total: usize,
    with_loop: bool,
) -> Result<Vec<Range<usize>>, String> {
    let last_cap = max_pattern_rows(max_total, with_loop);
    if pattern_rows <= last_cap {
        return Ok(vec![0..pattern_rows]);
    }
    let too_short = || {
        "The cards are too short to split this pattern. Pick a larger sheet or change the \
         card settings."
            .to_string()
    };
    let cap = max_total.saturating_sub(LOOP_ROWS);
    if cap < MIN_PATTERN_ROWS {
        return Err(too_short());
    }
    let cards = 1 + (pattern_rows - last_cap).div_ceil(cap);
    let mut sizes = vec![cap; cards - 1];
    let mut rest = pattern_rows - cap * (cards - 1);
    if rest < MIN_PATTERN_ROWS {
        let moved = MIN_PATTERN_ROWS - rest;
        let before = sizes.last_mut().expect("at least two cards");
        if *before < MIN_PATTERN_ROWS + moved {
            return Err(too_short());
        }
        *before -= moved;
        rest += moved;
    }
    sizes.push(rest);
    let mut start = 0;
    Ok(sizes
        .into_iter()
        .map(|size| {
            start += size;
            start - size..start
        })
        .collect())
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

    #[test]
    fn a_pattern_that_fits_is_one_card() {
        assert_eq!(split_cards(53, 57, true), Ok(vec![0..53]));
        assert_eq!(split_cards(57, 57, false), Ok(vec![0..57]));
    }

    #[test]
    fn long_pattern_fills_cards_to_the_sheet_limit() {
        // A4, loop on, 120 rows: 53 + 53 + 14.
        assert_eq!(
            split_cards(120, 57, true),
            Ok(vec![0..53, 53..106, 106..120])
        );
        // Loop off: the last card may use all 57 rows; the other cards keep room for
        // 4 joining rows.
        assert_eq!(split_cards(110, 57, false), Ok(vec![0..53, 53..110]));
        assert_eq!(split_cards(58, 57, false), Ok(vec![0..46, 46..58]));
    }

    #[test]
    fn short_rest_borrows_from_the_card_before() {
        // 55 rows, loop on: 53 + 2 gives 43 + 12.
        assert_eq!(split_cards(55, 57, true), Ok(vec![0..43, 43..55]));
    }

    #[test]
    fn cards_too_short_to_split_give_an_error() {
        // 16 pattern rows per card: 17 rows need 2 cards, and the first would get only 5.
        assert!(split_cards(17, 20, true).is_err());
        // 11 pattern rows per card: less than 12.
        assert!(split_cards(30, 15, true).is_err());
    }

    #[test]
    fn split_covers_every_row_once_and_respects_limits() {
        for rows in MIN_PATTERN_ROWS..400 {
            for with_loop in [true, false] {
                let cards = split_cards(rows, 57, with_loop).unwrap();
                assert_eq!(cards.first().unwrap().start, 0);
                assert_eq!(cards.last().unwrap().end, rows);
                for pair in cards.windows(2) {
                    assert_eq!(pair[0].end, pair[1].start);
                    assert!(pair[0].len() <= 53);
                }
                let last = cards.last().unwrap().len();
                assert!(last <= if with_loop { 53 } else { 57 });
                assert!(cards.iter().all(|c| c.len() >= MIN_PATTERN_ROWS));
            }
        }
    }
}
