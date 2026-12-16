//! ASCII DXF R12 export of a card, in mm, in sheet coordinates.

use std::f64::consts::TAU;
use std::fmt::Display;

use crate::geometry::{
    CardDimensions, Hole, HoleKind, card_length, fixed_holes, outline, pattern_holes,
};
use crate::pattern::Row;
use crate::sheet::SheetFormat;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DxfOptions {
    /// Write each hole as a closed 32-segment polyline instead of a circle.
    pub holes_as_polygons: bool,
}

const POLYGON_SEGMENTS: usize = 32;

/// (name, AutoCAD colour index)
const LAYERS: [(&str, u8); 4] = [
    ("FEED_HOLES", 3),
    ("CORNER_HOLES", 5),
    ("PATTERN_HOLES", 1),
    ("OUTLINE", 7),
];

/// DXF position of the card's bottom-left corner: the card is centred on the sheet.
pub fn card_offset(d: &CardDimensions, total_rows: usize, sheet: &SheetFormat) -> (f64, f64) {
    let l = card_length(d, total_rows);
    ((sheet.width - d.width) / 2.0, (sheet.height - l) / 2.0)
}

/// The DXF file for a card with these `rows` (all card rows: pattern + loop, or the
/// test rows). Holes come first, the outline last, so a cutter cuts the outline last.
pub fn write_dxf(
    d: &CardDimensions,
    rows: &[Row],
    sheet: &SheetFormat,
    options: DxfOptions,
) -> String {
    let total = rows.len();
    let l = card_length(d, total);
    let (ox, oy) = card_offset(d, total, sheet);
    let to_dxf = |(x, y): (f64, f64)| (ox + x, oy + l - y);

    let mut w = Writer::default();
    w.section("HEADER");
    w.pair(9, "$ACADVER");
    w.pair(1, "AC1009");
    w.pair(9, "$INSUNITS");
    w.pair(70, 4);
    w.pair(9, "$EXTMIN");
    w.point((0.0, 0.0));
    w.pair(9, "$EXTMAX");
    w.point((sheet.width, sheet.height));
    w.end_section();

    w.section("TABLES");
    w.pair(0, "TABLE");
    w.pair(2, "LTYPE");
    w.pair(70, 1);
    w.pair(0, "LTYPE");
    w.pair(2, "CONTINUOUS");
    w.pair(70, 0);
    w.pair(3, "Solid line");
    w.pair(72, 65);
    w.pair(73, 0);
    w.float(40, 0.0);
    w.pair(0, "ENDTAB");
    w.pair(0, "TABLE");
    w.pair(2, "LAYER");
    w.pair(70, LAYERS.len());
    for (name, colour) in LAYERS {
        w.pair(0, "LAYER");
        w.pair(2, name);
        w.pair(70, 0);
        w.pair(62, colour);
        w.pair(6, "CONTINUOUS");
    }
    w.pair(0, "ENDTAB");
    w.end_section();

    w.section("ENTITIES");
    let mut holes = fixed_holes(d, total);
    holes.extend(pattern_holes(d, rows));
    for kind in [HoleKind::Feed, HoleKind::Corner, HoleKind::Pattern] {
        for hole in holes.iter().filter(|h| h.kind == kind) {
            let centre = to_dxf((hole.x, hole.y));
            if options.holes_as_polygons {
                w.polyline(layer_name(kind), &polygon(hole, centre));
            } else {
                w.circle(layer_name(kind), centre, hole.diameter / 2.0);
            }
        }
    }
    let points: Vec<_> = outline(d, total).into_iter().map(to_dxf).collect();
    w.polyline("OUTLINE", &points);
    w.end_section();
    w.pair(0, "EOF");
    w.out
}

fn layer_name(kind: HoleKind) -> &'static str {
    match kind {
        HoleKind::Feed => "FEED_HOLES",
        HoleKind::Corner => "CORNER_HOLES",
        HoleKind::Pattern => "PATTERN_HOLES",
    }
}

fn polygon(hole: &Hole, (cx, cy): (f64, f64)) -> Vec<(f64, f64)> {
    let r = hole.diameter / 2.0;
    (0..POLYGON_SEGMENTS)
        .map(|i| {
            let a = TAU * i as f64 / POLYGON_SEGMENTS as f64;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// Writes DXF group code / value pairs with CRLF line ends.
#[derive(Default)]
struct Writer {
    out: String,
}

impl Writer {
    fn pair(&mut self, code: u16, value: impl Display) {
        self.out.push_str(&format!("{code:>3}\r\n{value}\r\n"));
    }

    fn float(&mut self, code: u16, value: f64) {
        self.pair(code, format!("{value:.4}"));
    }

    fn point(&mut self, (x, y): (f64, f64)) {
        self.float(10, x);
        self.float(20, y);
        self.float(30, 0.0);
    }

    fn section(&mut self, name: &str) {
        self.pair(0, "SECTION");
        self.pair(2, name);
    }

    fn end_section(&mut self) {
        self.pair(0, "ENDSEC");
    }

    fn circle(&mut self, layer: &str, centre: (f64, f64), radius: f64) {
        self.pair(0, "CIRCLE");
        self.pair(8, layer);
        self.point(centre);
        self.float(40, radius);
    }

    /// Closed polyline.
    fn polyline(&mut self, layer: &str, points: &[(f64, f64)]) {
        self.pair(0, "POLYLINE");
        self.pair(8, layer);
        self.pair(66, 1);
        self.point((0.0, 0.0));
        self.pair(70, 1);
        for &p in points {
            self.pair(0, "VERTEX");
            self.pair(8, layer);
            self.point(p);
        }
        self.pair(0, "SEQEND");
        self.pair(8, layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::COLUMNS;
    use crate::pattern::Pattern;
    use crate::sheet::sheet_by_name;
    use dxf::entities::{EntityType, Polyline};

    fn d() -> CardDimensions {
        CardDimensions::default()
    }

    fn a4() -> SheetFormat {
        sheet_by_name("A4")
    }

    /// 24 pattern rows + loop = 28 card rows; (0,0) and (1,11) punched, so 4 holes.
    fn rows28() -> Vec<Row> {
        let mut p = Pattern::new(24);
        p.set(0, 0, true);
        p.set(1, COLUMNS - 1, true);
        p.card_rows(true)
    }

    fn load(text: &str) -> dxf::Drawing {
        dxf::Drawing::load(&mut std::io::Cursor::new(text.as_bytes())).expect("valid DXF")
    }

    fn count_circles(dr: &dxf::Drawing, layer: &str) -> usize {
        dr.entities()
            .filter(|e| e.common.layer == layer && matches!(e.specific, EntityType::Circle(_)))
            .count()
    }

    fn polylines<'a>(dr: &'a dxf::Drawing, layer: &str) -> Vec<&'a Polyline> {
        dr.entities()
            .filter(|e| e.common.layer == layer)
            .filter_map(|e| match &e.specific {
                EntityType::Polyline(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    fn circle_at(dr: &dxf::Drawing, layer: &str, x: f64, y: f64, r: f64) -> bool {
        dr.entities().any(|e| {
            e.common.layer == layer
                && matches!(&e.specific, EntityType::Circle(c)
                    if (c.center.x - x).abs() < 1e-3 && (c.center.y - y).abs() < 1e-3 && (c.radius - r).abs() < 1e-3)
        })
    }

    #[test]
    fn file_frame() {
        let t = write_dxf(&d(), &rows28(), &a4(), DxfOptions::default());
        assert!(t.starts_with("  0\r\nSECTION\r\n"));
        assert!(t.contains("AC1009") && t.ends_with("EOF\r\n"));
    }

    #[test]
    fn entity_counts_per_layer() {
        let dr = load(&write_dxf(&d(), &rows28(), &a4(), DxfOptions::default()));
        assert_eq!(count_circles(&dr, "FEED_HOLES"), 56);
        assert_eq!(count_circles(&dr, "CORNER_HOLES"), 8);
        assert_eq!(count_circles(&dr, "PATTERN_HOLES"), 4);
        let outlines = polylines(&dr, "OUTLINE");
        assert_eq!(outlines.len(), 1);
        assert_eq!(outlines[0].vertices().count(), 16);
        assert!(outlines[0].is_closed());
    }

    #[test]
    fn outline_is_last_entity() {
        let dr = load(&write_dxf(&d(), &rows28(), &a4(), DxfOptions::default()));
        assert_eq!(dr.entities().last().unwrap().common.layer, "OUTLINE");
    }

    #[test]
    fn card_is_centred_and_y_flipped() {
        assert_eq!(card_offset(&d(), 28, &a4()), (34.0, 78.0));
        let dr = load(&write_dxf(&d(), &rows28(), &a4(), DxfOptions::default()));
        // pattern hole row 0 col 0: card (21.5, 3.0) -> DXF (55.5, 216.0)
        assert!(circle_at(&dr, "PATTERN_HOLES", 55.5, 216.0, 2.0));
    }

    #[test]
    fn polygon_option() {
        let options = DxfOptions {
            holes_as_polygons: true,
        };
        let dr = load(&write_dxf(&d(), &rows28(), &a4(), options));
        let circles = dr
            .entities()
            .filter(|e| matches!(e.specific, EntityType::Circle(_)))
            .count();
        assert_eq!(circles, 0);
        let holes = polylines(&dr, "FEED_HOLES");
        assert_eq!(holes.len(), 56);
        assert!(
            holes
                .iter()
                .all(|p| p.vertices().count() == 32 && p.is_closed())
        );
    }
}
