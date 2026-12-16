//! Card geometry for the Toyota KS858 punch card.
//!
//! Card coordinates: x across the card (0 = left long edge), y along the card
//! (0 = top end edge, growing downwards). All values in millimetres.

use serde::{Deserialize, Serialize};

/// Pattern columns on the card (fixed).
pub const COLUMNS: usize = 12;
/// Minimum pattern rows (loop rows not counted).
pub const MIN_PATTERN_ROWS: usize = 12;
/// Rows added at the bottom when "loop" is on: copies of pattern rows 1–4.
pub const LOOP_ROWS: usize = 4;
/// Pattern rows of a new card.
pub const DEFAULT_PATTERN_ROWS: usize = 24;

/// All card dimensions. Defaults are measured from the user's KS858 sample card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CardDimensions {
    pub width: f64,
    pub narrow_width: f64,
    pub narrow_length: f64,
    pub corner_cut: f64,
    pub pattern_hole_diameter: f64,
    pub column_pitch: f64,
    pub first_column_x: f64,
    pub row_pitch: f64,
    pub first_row_y: f64,
    pub feed_hole_diameter: f64,
    pub feed_hole_x: f64,
    pub corner_hole_diameter: f64,
    /// Measured from the edge of the narrow end part.
    pub corner_hole_x: f64,
    pub corner_hole_y1: f64,
    pub corner_hole_y2: f64,
}

impl Default for CardDimensions {
    fn default() -> Self {
        Self {
            width: 142.0,
            narrow_width: 140.0,
            narrow_length: 20.0,
            corner_cut: 4.0,
            pattern_hole_diameter: 4.0,
            column_pitch: 9.0,
            first_column_x: 21.5,
            row_pitch: 5.0,
            first_row_y: 3.0,
            feed_hole_diameter: 3.0,
            feed_hole_x: 13.75,
            corner_hole_diameter: 4.0,
            corner_hole_x: 5.5,
            corner_hole_y1: 5.5,
            corner_hole_y2: 15.5,
        }
    }
}

impl CardDimensions {
    /// Checks that the dimensions give a usable card.
    pub fn validate(&self) -> Result<(), String> {
        let values = [
            ("card width", self.width),
            ("narrow end width", self.narrow_width),
            ("narrow end length", self.narrow_length),
            ("corner cut", self.corner_cut),
            ("pattern hole diameter", self.pattern_hole_diameter),
            ("column pitch", self.column_pitch),
            ("first column position", self.first_column_x),
            ("row pitch", self.row_pitch),
            ("first row position", self.first_row_y),
            ("feed hole diameter", self.feed_hole_diameter),
            ("feed hole position", self.feed_hole_x),
            ("corner hole diameter", self.corner_hole_diameter),
            ("corner hole position", self.corner_hole_x),
            ("corner hole 1 position", self.corner_hole_y1),
            ("corner hole 2 position", self.corner_hole_y2),
        ];
        for (name, value) in values {
            if !(value > 0.0 && value.is_finite()) {
                return Err(format!("{name} must be greater than 0"));
            }
        }
        if self.narrow_width > self.width {
            return Err("narrow end width is larger than the card width".into());
        }
        if self.corner_cut >= self.narrow_length {
            return Err("corner cut must be shorter than the narrow end length".into());
        }
        if self.corner_hole_y1 >= self.corner_hole_y2 {
            return Err("corner hole 1 must be closer to the end edge than corner hole 2".into());
        }
        let r = self.pattern_hole_diameter / 2.0;
        if self.first_column_x - r <= 0.0 || column_x(self, COLUMNS - 1) + r >= self.width {
            return Err("pattern columns do not fit on the card".into());
        }
        if self.column_pitch <= self.pattern_hole_diameter {
            return Err("column pitch must be larger than the pattern hole diameter".into());
        }
        if self.row_pitch <= self.pattern_hole_diameter.max(self.feed_hole_diameter) {
            return Err("row pitch must be larger than the hole diameters".into());
        }
        if 2.0 * self.narrow_length >= card_length(self, MIN_PATTERN_ROWS) {
            return Err("narrow ends are too long for a 12-row card".into());
        }
        let feed_r = self.feed_hole_diameter / 2.0;
        if self.feed_hole_x - feed_r <= self.step() {
            return Err("feed holes are outside the card".into());
        }
        if self.feed_hole_x + feed_r >= self.first_column_x - r {
            return Err("feed holes overlap the pattern columns".into());
        }
        // Corner holes, measured from the narrow edge and the end edge.
        let corner_r = self.corner_hole_diameter / 2.0;
        let (cx, cy) = (self.corner_hole_x, self.corner_hole_y1);
        if cx - corner_r <= 0.0 || cy - corner_r <= 0.0 {
            return Err("corner holes are outside the card".into());
        }
        if (cx + cy - self.corner_cut) / std::f64::consts::SQRT_2 <= corner_r {
            return Err("corner holes are cut by the 45° corner".into());
        }
        if self.step() + cx + corner_r >= self.feed_hole_x - feed_r {
            return Err("corner holes overlap the feed holes".into());
        }
        let min_length = card_length(self, MIN_PATTERN_ROWS);
        if min_length - self.corner_hole_y2 - corner_r <= self.corner_hole_y2 + corner_r {
            return Err("corner holes at both ends overlap on a 12-row card".into());
        }
        Ok(())
    }

    /// Width of the step at each side of the narrow end part.
    fn step(&self) -> f64 {
        (self.width - self.narrow_width) / 2.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoleKind {
    Feed,
    Corner,
    Pattern,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    pub kind: HoleKind,
    pub x: f64,
    pub y: f64,
    pub diameter: f64,
}

/// Card length for `total_rows` rows (pattern + loop rows).
pub fn card_length(d: &CardDimensions, total_rows: usize) -> f64 {
    total_rows.saturating_sub(1) as f64 * d.row_pitch + 2.0 * d.first_row_y
}

/// y of the centre of row `row` (0-based).
pub fn row_y(d: &CardDimensions, row: usize) -> f64 {
    d.first_row_y + row as f64 * d.row_pitch
}

/// x of the centre of pattern column `col` (0-based).
pub fn column_x(d: &CardDimensions, col: usize) -> f64 {
    d.first_column_x + col as f64 * d.column_pitch
}

/// Card outline: 16 points, clockwise from the top left. Not closed.
pub fn outline(d: &CardDimensions, total_rows: usize) -> Vec<(f64, f64)> {
    let (w, s, c, e) = (d.width, d.step(), d.corner_cut, d.narrow_length);
    let l = card_length(d, total_rows);
    vec![
        (s + c, 0.0),
        (w - s - c, 0.0),
        (w - s, c),
        (w - s, e),
        (w, e),
        (w, l - e),
        (w - s, l - e),
        (w - s, l - c),
        (w - s - c, l),
        (s + c, l),
        (s, l - c),
        (s, l - e),
        (0.0, l - e),
        (0.0, e),
        (s, e),
        (s, c),
    ]
}

/// Feed holes (per row: left, then right) followed by the 8 corner holes.
pub fn fixed_holes(d: &CardDimensions, total_rows: usize) -> Vec<Hole> {
    let mut holes = Vec::with_capacity(total_rows * 2 + 8);
    for row in 0..total_rows {
        let y = row_y(d, row);
        for x in [d.feed_hole_x, d.width - d.feed_hole_x] {
            holes.push(Hole {
                kind: HoleKind::Feed,
                x,
                y,
                diameter: d.feed_hole_diameter,
            });
        }
    }
    let l = card_length(d, total_rows);
    let left = d.step() + d.corner_hole_x;
    for y in [
        d.corner_hole_y1,
        d.corner_hole_y2,
        l - d.corner_hole_y2,
        l - d.corner_hole_y1,
    ] {
        for x in [left, d.width - left] {
            holes.push(Hole {
                kind: HoleKind::Corner,
                x,
                y,
                diameter: d.corner_hole_diameter,
            });
        }
    }
    holes
}

/// One hole per punched cell.
pub fn pattern_holes(d: &CardDimensions, rows: &[[bool; COLUMNS]]) -> Vec<Hole> {
    rows.iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.iter()
                .enumerate()
                .filter(|(_, on)| **on)
                .map(move |(c, _)| Hole {
                    kind: HoleKind::Pattern,
                    x: column_x(d, c),
                    y: row_y(d, r),
                    diameter: d.pattern_hole_diameter,
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_length_matches_sample() {
        let d = CardDimensions::default();
        assert_eq!(card_length(&d, 28), 141.0);
        assert_eq!(card_length(&d, 64), 321.0);
    }

    #[test]
    fn rows_and_columns() {
        let d = CardDimensions::default();
        assert_eq!(row_y(&d, 0), 3.0);
        assert_eq!(row_y(&d, 10), 53.0);
        assert_eq!(column_x(&d, 0), 21.5);
        assert_eq!(column_x(&d, 11), 120.5);
    }

    #[test]
    fn outline_points() {
        let o = outline(&CardDimensions::default(), 28); // L = 141
        assert_eq!(o.len(), 16);
        assert_eq!(o[0], (5.0, 0.0));
        assert_eq!(o[1], (137.0, 0.0));
        assert!(o.contains(&(142.0, 20.0)) && o.contains(&(142.0, 121.0)));
        assert!(o.contains(&(137.0, 141.0)) && o.contains(&(0.0, 20.0)));
    }

    #[test]
    fn fixed_hole_positions() {
        let h = fixed_holes(&CardDimensions::default(), 28);
        let feed: Vec<_> = h.iter().filter(|h| h.kind == HoleKind::Feed).collect();
        let corner: Vec<_> = h.iter().filter(|h| h.kind == HoleKind::Corner).collect();
        assert_eq!(feed.len(), 56);
        assert!(
            feed.iter()
                .all(|h| (h.x == 13.75 || h.x == 128.25) && h.diameter == 3.0)
        );
        assert_eq!(corner.len(), 8);
        for y in [5.5, 15.5, 125.5, 135.5] {
            assert!(corner.iter().any(|h| h.x == 6.5 && h.y == y));
            assert!(corner.iter().any(|h| h.x == 135.5 && h.y == y));
        }
    }

    #[test]
    fn pattern_hole_positions() {
        let mut rows = vec![[false; COLUMNS]; 3];
        rows[0][0] = true;
        rows[2][11] = true;
        let h = pattern_holes(&CardDimensions::default(), &rows);
        assert_eq!(
            h,
            vec![
                Hole {
                    kind: HoleKind::Pattern,
                    x: 21.5,
                    y: 3.0,
                    diameter: 4.0
                },
                Hole {
                    kind: HoleKind::Pattern,
                    x: 120.5,
                    y: 13.0,
                    diameter: 4.0
                },
            ]
        );
    }

    #[test]
    fn loop_overlap_aligns_corner_holes() {
        // 24 pattern rows + 4 loop rows: loop row 24 lies on row 0 when the card is joined
        let d = CardDimensions::default();
        let l = card_length(&d, 28);
        let shift = row_y(&d, 24) - row_y(&d, 0);
        assert_eq!(l - d.corner_hole_y2 - shift, d.corner_hole_y1);
        assert_eq!(l - d.corner_hole_y1 - shift, d.corner_hole_y2);
    }

    #[test]
    fn validate_rejects_holes_off_card_or_merged() {
        let ok = CardDimensions::default();
        let bad = |d: CardDimensions| d.validate().is_err();
        assert!(
            bad(CardDimensions {
                feed_hole_x: 200.0,
                ..ok.clone()
            }),
            "feed hole off card"
        );
        assert!(
            bad(CardDimensions {
                feed_hole_x: 2.0,
                ..ok.clone()
            }),
            "feed hole over narrow edge"
        );
        assert!(
            bad(CardDimensions {
                feed_hole_x: 20.0,
                ..ok.clone()
            }),
            "feed hole on column 1"
        );
        assert!(
            bad(CardDimensions {
                corner_hole_x: 1.0,
                ..ok.clone()
            }),
            "corner hole over edge"
        );
        assert!(
            bad(CardDimensions {
                corner_hole_x: 10.0,
                ..ok.clone()
            }),
            "corner hole on feed hole"
        );
        assert!(
            bad(CardDimensions {
                corner_cut: 9.0,
                ..ok.clone()
            }),
            "corner hole in the cut"
        );
        assert!(
            bad(CardDimensions {
                corner_cut: 75.0,
                narrow_length: 80.0,
                ..ok.clone()
            }),
            "cut too wide"
        );
        assert!(
            bad(CardDimensions {
                narrow_length: 35.0,
                ..ok.clone()
            }),
            "ends overlap on a 12-row card"
        );
        assert!(
            bad(CardDimensions {
                row_pitch: 3.9,
                ..ok.clone()
            }),
            "holes merge along the card"
        );
        assert!(
            bad(CardDimensions {
                column_pitch: 3.9,
                ..ok.clone()
            }),
            "holes merge across the card"
        );
    }

    #[test]
    fn validate_rejects_broken_dimensions() {
        let ok = CardDimensions::default();
        assert!(ok.validate().is_ok());
        assert!(
            CardDimensions {
                row_pitch: 0.0,
                ..ok.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            CardDimensions {
                narrow_width: 150.0,
                ..ok.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            CardDimensions {
                column_pitch: 12.0,
                ..ok.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            CardDimensions {
                corner_hole_y1: 20.0,
                ..ok.clone()
            }
            .validate()
            .is_err()
        );
    }
}
