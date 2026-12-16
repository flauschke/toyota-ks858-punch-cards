//! The PDF card page: the card at 1:1 scale, row numbers, file name, notes and a test ruler.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::geometry::{
    COLUMNS, CardDimensions, card_length, column_x, fixed_holes, outline, pattern_holes, row_y,
};
use crate::pattern::Row;
use crate::pdf_file::Page;
use crate::pdf_text::{text_width, wrap};
use crate::sheet::SheetFormat;

/// Space left of the card for the row numbers.
const NUMBER_COLUMN: f64 = 8.0;
/// Gap between the card and the right column.
const COLUMN_GAP: f64 = 6.0;
/// The right column must be at least this wide.
const MIN_COLUMN: f64 = 30.0;
const LINE_WIDTH: f64 = 0.2;
const SMALL: f64 = 2.8;
const TITLE: f64 = 3.5;
const LINE_HEIGHT: f64 = 1.35;
const RULER: f64 = 100.0;
/// Least distance from the ruler's zero end to the bottom page edge, so a printer prints it.
const RULER_MIN_EDGE: f64 = 10.0;
/// Space between the last notes line and the top of the ruler.
const RULER_CLEARANCE: f64 = 5.0;
const EMPTY_GRAY: f64 = 0.85;
const LOOP_GRAY: f64 = 0.55;

/// Text for the right column.
pub struct PdfInfo {
    pub file_name: String,
    pub date: String,
    pub notes: String,
}

pub struct PdfOutput {
    pub bytes: Vec<u8>,
    /// `true` if the notes did not fit and were cut.
    pub notes_cut: bool,
}

/// Page position (mm, y down) of the card's top-left corner: a column for row numbers
/// left of the card, centred vertically.
pub fn card_origin(
    d: &CardDimensions,
    total_rows: usize,
    sheet: &SheetFormat,
    margin: f64,
) -> (f64, f64) {
    (
        margin + NUMBER_COLUMN,
        (sheet.height - card_length(d, total_rows)) / 2.0,
    )
}

/// `Err` with a message for the user if the notes column does not fit next to the card.
pub fn check_pdf_layout(
    d: &CardDimensions,
    sheet: &SheetFormat,
    margin: f64,
) -> Result<(), String> {
    let col_w = column_width(d, sheet, margin);
    if col_w < MIN_COLUMN {
        return Err(format!(
            "No room for the PDF notes column ({col_w:.0} mm, needs {MIN_COLUMN:.0} mm). \
             Make the margin smaller or pick a wider sheet."
        ));
    }
    Ok(())
}

/// Width of the right column (file name, notes, ruler).
fn column_width(d: &CardDimensions, sheet: &SheetFormat, margin: f64) -> f64 {
    sheet.width - margin - (margin + NUMBER_COLUMN + d.width + COLUMN_GAP)
}

/// y of the ruler's zero end: at the bottom margin, but at least `RULER_MIN_EDGE` from the edge.
fn ruler_bottom(sheet: &SheetFormat, margin: f64) -> f64 {
    sheet.height - margin.max(RULER_MIN_EDGE)
}

/// The PDF page for a card with these `rows` (all card rows: pattern + loop, or the test
/// rows). `rows[pattern_rows..]` are loop rows.
pub fn write_pdf(
    d: &CardDimensions,
    rows: &[Row],
    pattern_rows: usize,
    sheet: &SheetFormat,
    margin: f64,
    info: &PdfInfo,
) -> Result<PdfOutput, String> {
    let total = rows.len();
    let (ox, oy) = card_origin(d, total, sheet, margin);
    let at = |(x, y): (f64, f64)| (ox + x, oy + y);
    check_pdf_layout(d, sheet, margin)?;
    let col_x = ox + d.width + COLUMN_GAP;
    let col_w = column_width(d, sheet, margin);

    let mut page = Page::new(sheet.width, sheet.height);
    page.line_width(LINE_WIDTH);

    // Card: outline and fixed holes as lines, empty positions light grey, punched holes filled.
    page.stroke_gray(0.0);
    let points: Vec<_> = outline(d, total).into_iter().map(at).collect();
    page.polygon(&points);
    for hole in fixed_holes(d, total) {
        page.circle(at((hole.x, hole.y)), hole.diameter, false);
    }
    page.stroke_gray(EMPTY_GRAY);
    for (r, row) in rows.iter().enumerate() {
        for c in (0..COLUMNS).filter(|&c| !row[c]) {
            page.circle(
                at((column_x(d, c), row_y(d, r))),
                d.pattern_hole_diameter,
                false,
            );
        }
    }
    page.stroke_gray(0.0);
    page.fill_gray(0.0);
    for hole in pattern_holes(d, rows) {
        page.circle(at((hole.x, hole.y)), hole.diameter, true);
    }

    // Row numbers, right-aligned left of the card. Loop rows: 1' … 4' in grey.
    for r in 0..total {
        let label = if r < pattern_rows {
            (r + 1).to_string()
        } else {
            format!("{}'", r - pattern_rows + 1)
        };
        page.fill_gray(if r < pattern_rows { 0.0 } else { LOOP_GRAY });
        let x = ox - 2.0 - text_width(&label, SMALL, false);
        page.text(x, oy + row_y(d, r) + 1.0, SMALL, false, &label);
    }
    page.fill_gray(0.0);

    // Right column: file name, date and row count, then the notes.
    let mut y = oy;
    for line in wrap(&info.file_name, col_w, TITLE, true) {
        y += LINE_HEIGHT * TITLE;
        page.text(col_x, y, TITLE, true, &line);
    }
    y += LINE_HEIGHT * SMALL;
    let summary = format!("{} · {total} rows", info.date);
    page.text(col_x, y, SMALL, false, &summary);
    y += 4.0;

    let ruler_bottom = ruler_bottom(sheet, margin);
    let ruler_top = ruler_bottom - RULER;
    let mut notes_cut = false;
    if !info.notes.trim().is_empty() {
        let step = LINE_HEIGHT * SMALL;
        let limit = ruler_top - RULER_CLEARANCE;
        // Lines that fit below the "Notes" heading.
        let room = ((limit - y) / step).floor() as i64 - 1;
        let mut lines = wrap(info.notes.trim_end(), col_w, SMALL, false);
        if room < 1 {
            notes_cut = true;
            lines.clear();
        } else if lines.len() > room as usize {
            notes_cut = true;
            lines.truncate(room as usize);
            if let Some(last) = lines.last_mut() {
                while !last.is_empty() && text_width(&format!("{last}…"), SMALL, false) > col_w {
                    last.pop();
                }
                last.push('…');
            }
        }
        if !lines.is_empty() {
            y += step;
            page.text(col_x, y, SMALL, true, "Notes");
            for line in lines {
                y += step;
                page.text(col_x, y, SMALL, false, &line);
            }
        }
    }

    // Test ruler: 100 mm along the card direction, ticks every 10 mm.
    let rx = col_x + 2.0;
    page.line((rx, ruler_top), (rx, ruler_bottom));
    for i in 0..=10 {
        let ty = ruler_bottom - f64::from(i) * 10.0;
        let len = if i % 5 == 0 { 5.0 } else { 3.0 };
        page.line((rx, ty), (rx + len, ty));
    }
    page.text(rx + 6.0, ruler_bottom, SMALL, false, "0");
    page.text(rx + 6.0, ruler_top + 1.0, SMALL, false, "100 mm");
    let mut ty = ruler_top + RULER / 2.0;
    for line in wrap("must measure 100 mm", col_w - 8.0, SMALL, false) {
        page.text(rx + 6.0, ty, SMALL, false, &line);
        ty += LINE_HEIGHT * SMALL;
    }

    Ok(PdfOutput {
        bytes: page.finish(&info.file_name),
        notes_cut,
    })
}

/// Today's date (UTC) as `YYYY-MM-DD`.
pub fn utc_date_today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// (year, month, day) for days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::COLUMNS;
    use crate::sheet::sheet_by_name;

    fn info(notes: &str) -> PdfInfo {
        PdfInfo {
            file_name: "Mütze.txt".into(),
            date: "2026-12-16".into(),
            notes: notes.into(),
        }
    }

    /// (operators, Tj strings) of the page.
    fn page_ops(bytes: &[u8]) -> (Vec<String>, Vec<Vec<u8>>) {
        let doc = lopdf::Document::load_mem(bytes).unwrap();
        let content = doc.get_page_content(doc.get_pages()[&1]);
        let ops = lopdf::content::Content::decode(&content)
            .unwrap()
            .operations;
        let texts = ops
            .iter()
            .filter(|o| o.operator == "Tj")
            .map(|o| o.operands[0].as_str().unwrap().to_vec())
            .collect();
        (ops.into_iter().map(|o| o.operator).collect(), texts)
    }

    fn rows_with(punched: &[(usize, usize)], n: usize) -> Vec<Row> {
        let mut rows = vec![[false; COLUMNS]; n];
        for &(r, c) in punched {
            rows[r][c] = true;
        }
        rows
    }

    #[test]
    fn draws_punched_holes_filled_and_row_numbers() {
        let d = CardDimensions::default();
        let rows = rows_with(&[(0, 0), (1, 5), (13, 11)], 16); // 12 pattern + 4 loop
        let out = write_pdf(&d, &rows, 12, &sheet_by_name("A4"), 5.0, &info("")).unwrap();
        let (ops, texts) = page_ops(&out.bytes);
        assert_eq!(ops.iter().filter(|o| *o == "f").count(), 3);
        for t in ["1", "12", "1'", "4'", "16 rows"] {
            assert!(
                texts.iter().any(|s| s.ends_with(t.as_bytes())),
                "missing {t}"
            );
        }
        assert!(texts.iter().any(|s| s == b"M\xFCtze.txt"));
        assert!(!texts.iter().any(|s| s == b"Notes"));
        assert!(!out.notes_cut);
    }

    #[test]
    fn card_sits_left_and_is_vertically_centred() {
        let d = CardDimensions::default();
        let a4 = sheet_by_name("A4");
        let (x, y) = card_origin(&d, 28, &a4, 5.0);
        assert_eq!(x, 13.0);
        assert!((y - (297.0 - card_length(&d, 28)) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn notes_are_printed() {
        let d = CardDimensions::default();
        let out = write_pdf(
            &d,
            &rows_with(&[], 16),
            12,
            &sheet_by_name("A4"),
            5.0,
            &info("Main yarn grey\nTension 6"),
        )
        .unwrap();
        let (_, texts) = page_ops(&out.bytes);
        for t in [
            "Notes",
            "Main yarn grey",
            "Tension 6",
            "must measure 100 mm",
        ] {
            assert!(texts.iter().any(|s| s == t.as_bytes()), "missing {t}");
        }
    }

    #[test]
    fn long_notes_are_cut() {
        let d = CardDimensions::default();
        let notes = "line\n".repeat(200);
        let out = write_pdf(
            &d,
            &rows_with(&[], 16),
            12,
            &sheet_by_name("A4"),
            5.0,
            &info(&notes),
        )
        .unwrap();
        assert!(out.notes_cut);
        let (_, texts) = page_ops(&out.bytes);
        assert!(texts.iter().any(|s| s.ends_with(b"\x85"))); // "…" in Windows-1252
    }

    #[test]
    fn narrow_column_is_an_error() {
        let d = CardDimensions {
            width: 175.0,
            narrow_width: 173.0,
            ..Default::default()
        };
        assert!(d.validate().is_ok());
        let r = write_pdf(
            &d,
            &rows_with(&[], 16),
            12,
            &sheet_by_name("A4"),
            5.0,
            &info(""),
        );
        assert!(r.is_err());
    }

    #[test]
    fn layout_error_names_the_margin() {
        let d = CardDimensions::default();
        let a4 = sheet_by_name("A4");
        assert_eq!(check_pdf_layout(&d, &a4, 5.0), Ok(()));
        let err = check_pdf_layout(&d, &a4, 13.0).unwrap_err();
        assert!(err.contains("margin"), "{err}");
    }

    #[test]
    fn ruler_keeps_clear_of_the_page_edge() {
        let a4 = sheet_by_name("A4");
        assert_eq!(ruler_bottom(&a4, 0.0), 287.0);
        assert_eq!(ruler_bottom(&a4, 20.0), 277.0);
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11016), (2000, 2, 29));
        assert_eq!(civil_from_days(19723), (2024, 1, 1));
    }
}
