//! Import of `.chart` files from a knitting chart app.
//!
//! The file is a Protocol Buffers message. Known fields:
//!
//! | Field | Type | Contents |
//! |---|---|---|
//! | 1 | varint | width (stitches) |
//! | 2, 3 | varint | height (rows) |
//! | 4 | string | chart name |
//! | 5 | message, repeated | palette colour (RGBA in a fixed32) |
//! | 9 | bytes | cells: one palette index per cell, row by row from the top row, each row from left to right |
//!
//! Palette index 0 is the background. Every other index is a hole.

use crate::geometry::COLUMNS;
use crate::pattern::{ParsedPattern, Row, parsed_from_rows};

const FIELD_WIDTH: u64 = 1;
const FIELD_CELLS: u64 = 9;

/// Reads a `.chart` file. The chart must be `COLUMNS` stitches wide.
pub fn parse_chart(bytes: &[u8]) -> Result<ParsedPattern, String> {
    let mut reader = Reader { bytes, pos: 0 };
    let mut width = None;
    let mut cells: Option<&[u8]> = None;
    while !reader.at_end() {
        let key = reader.varint()?;
        let (field, wire_type) = (key >> 3, key & 7);
        // As in Protocol Buffers: when a field occurs more than once, the last value is used.
        match wire_type {
            0 => {
                let value = reader.varint()?;
                if field == FIELD_WIDTH {
                    width = Some(value);
                }
            }
            1 => {
                reader.take(8)?;
            }
            2 => {
                let len = reader.varint()?;
                let data = reader.take(len)?;
                if field == FIELD_CELLS {
                    cells = Some(data);
                }
            }
            5 => {
                reader.take(4)?;
            }
            other => return Err(format!("not a chart file (unknown wire type {other})")),
        }
    }
    let width = width.ok_or("not a chart file (no width)")?;
    let cells = cells.ok_or("not a chart file (no cells)")?;
    if width != COLUMNS as u64 {
        return Err(format!(
            "the chart is {width} stitches wide, a punch card has {COLUMNS}"
        ));
    }
    let (chunks, rest) = cells.as_chunks::<COLUMNS>();
    if !rest.is_empty() {
        return Err(format!(
            "not a chart file ({} cells do not fill rows of {COLUMNS})",
            cells.len()
        ));
    }
    let rows: Vec<Row> = chunks.iter().map(|chunk| chunk.map(|c| c != 0)).collect();
    parsed_from_rows(rows, String::new())
}

/// Reads Protocol Buffers values. Every read checks the end of the data.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn at_end(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.bytes.get(self.pos).ok_or(DAMAGED)?;
            self.pos += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err(DAMAGED.into())
    }

    fn take(&mut self, len: u64) -> Result<&'a [u8], String> {
        let end = usize::try_from(len)
            .ok()
            .and_then(|len| self.pos.checked_add(len))
            .filter(|&end| end <= self.bytes.len())
            .ok_or(DAMAGED)?;
        let data = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(data)
    }
}

const DAMAGED: &str = "the chart file is damaged or not complete";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::COLUMNS;

    const EXAMPLE: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/example.chart"
    ));

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        while v >= 0x80 {
            out.push((v as u8 & 0x7f) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }

    fn varint_field(field: u64, v: u64, out: &mut Vec<u8>) {
        varint(field << 3, out);
        varint(v, out);
    }

    fn bytes_field(field: u64, data: &[u8], out: &mut Vec<u8>) {
        varint((field << 3) | 2, out);
        varint(data.len() as u64, out);
        out.extend_from_slice(data);
    }

    /// A chart file with `width` and the given cells.
    fn chart(width: u64, cells: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        varint_field(1, width, &mut out);
        varint_field(2, cells.len() as u64 / width.max(1), &mut out);
        bytes_field(9, cells, &mut out);
        out
    }

    fn row_text(row: &[bool; COLUMNS]) -> String {
        row.iter().map(|&on| if on { 'X' } else { '.' }).collect()
    }

    #[test]
    fn example_file_matches_the_chart_app() {
        let parsed = parse_chart(EXAMPLE).unwrap();
        let rows: Vec<String> = parsed.pattern.rows().iter().map(row_text).collect();
        // Top row first, left column first: as the chart app shows it.
        let expected = [
            "XX....X....X",
            "..X...X...X.",
            "..X...X...X.",
            ".X....X....X",
            "..XXXX.XXXX.",
            "......X.....",
            "......X.....",
            "......X.....",
            "......X.....",
            "......X.XX..",
            ".......X..X.",
            "..........X.",
            ".......X..X.",
            "......X.XX..",
        ];
        assert_eq!(rows, expected);
        assert!(!parsed.padded);
        assert_eq!(parsed.notes, "");
    }

    #[test]
    fn every_colour_except_the_background_is_a_hole() {
        let mut cells = vec![0u8; COLUMNS * 12];
        cells[0] = 1;
        cells[1] = 7;
        cells[2] = 200;
        let p = parse_chart(&chart(12, &cells)).unwrap().pattern;
        assert!(p.get(0, 0) && p.get(0, 1) && p.get(0, 2));
        assert!(!p.get(0, 3));
    }

    #[test]
    fn short_chart_is_padded_to_the_minimum_rows() {
        let mut cells = vec![0u8; COLUMNS * 3];
        cells[COLUMNS * 2 + 11] = 1;
        let parsed = parse_chart(&chart(12, &cells)).unwrap();
        assert!(parsed.padded);
        assert_eq!(parsed.pattern.len(), 12);
        assert!(parsed.pattern.get(2, 11));
    }

    #[test]
    fn unknown_fields_are_skipped() {
        let mut out = Vec::new();
        bytes_field(4, b"Name", &mut out);
        // fixed64 (wire type 1) and fixed32 (wire type 5).
        varint((20 << 3) | 1, &mut out);
        out.extend_from_slice(&[0; 8]);
        varint((11 << 3) | 5, &mut out);
        out.extend_from_slice(&0.8f32.to_le_bytes());
        out.extend(chart(12, &[1; COLUMNS * 12]));
        let p = parse_chart(&out).unwrap().pattern;
        assert!(p.get(11, 11));
    }

    #[test]
    fn chart_with_wrong_width_is_refused() {
        let err = parse_chart(&chart(10, &[0; 10 * 12])).unwrap_err();
        assert!(err.contains("10 stitches wide"), "{err}");
    }

    #[test]
    fn cells_that_do_not_fill_whole_rows_are_refused() {
        assert!(parse_chart(&chart(12, &[0; COLUMNS * 12 + 5])).is_err());
    }

    #[test]
    fn chart_without_cells_is_refused() {
        let mut out = Vec::new();
        varint_field(1, 12, &mut out);
        assert!(parse_chart(&out).is_err());
        assert!(parse_chart(&chart(12, &[])).is_err());
    }

    #[test]
    fn damaged_files_give_an_error_not_a_panic() {
        // The cells end at byte 261 and field 11 ends at byte 266: cut there, the file is
        // still a complete message.
        for len in (0..EXAMPLE.len()).filter(|&len| len != 261 && len != 266) {
            assert!(parse_chart(&EXAMPLE[..len]).is_err(), "length {len}");
        }
        assert!(parse_chart(&EXAMPLE[..261]).is_ok());
        assert!(parse_chart(b"# KS858 punch card pattern, X = hole\n").is_err());
        // Varint that never ends.
        assert!(
            parse_chart(&[
                0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
            ])
            .is_err()
        );
        // Length far past the end of the file.
        assert!(parse_chart(&[0x4a, 0xff, 0xff, 0xff, 0xff, 0x0f]).is_err());
    }
}
