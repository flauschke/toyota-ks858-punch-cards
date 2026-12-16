//! Draws the card to scale and maps screen positions to pattern cells.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};

use crate::geometry::{
    COLUMNS, CardDimensions, card_length, column_x, fixed_holes, outline, row_y,
};
use crate::pattern::Row;

/// Space around the card, in screen points.
const BORDER: f32 = 20.0;
/// Extra space left of the card for the row numbers.
const LABEL_SPACE: f32 = 30.0;

const CARD_FILL: Color32 = Color32::from_rgb(0xe8, 0xe6, 0xdf);
const CARD_EDGE: Color32 = Color32::from_rgb(0x9a, 0x97, 0x8e);
const LOOP_BAND: Color32 = Color32::from_rgb(0xd6, 0xd3, 0xca);
const EMPTY_RING: Color32 = Color32::from_rgb(0x8f, 0x8b, 0x80);
const LOOP_PUNCHED: Color32 = Color32::from_rgb(0x5d, 0x5b, 0x55);
const LOOP_EMPTY_RING: Color32 = Color32::from_rgb(0xbd, 0xb9, 0xae);
const HOVER: Color32 = Color32::from_rgb(0x5a, 0x9a, 0xd5);
const SPLIT: Color32 = Color32::from_rgb(0x2f, 0x6f, 0xb0);

/// Maps card mm to screen points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Screen points per mm.
    pub scale: f32,
    /// Screen position of card point (0, 0).
    pub origin: Pos2,
}

impl View {
    /// The largest view that shows the whole card inside `area`.
    pub fn fit(card_w: f64, card_l: f64, area: Rect) -> View {
        let avail = Vec2::new(
            (area.width() - 2.0 * BORDER - LABEL_SPACE).max(1.0),
            (area.height() - 2.0 * BORDER).max(1.0),
        );
        let scale = (avail.x / card_w as f32).min(avail.y / card_l as f32);
        let x = area.min.x + BORDER + LABEL_SPACE + (avail.x - card_w as f32 * scale) / 2.0;
        View {
            scale,
            origin: Pos2::new(x, area.min.y + BORDER),
        }
    }

    pub fn to_screen(&self, (x, y): (f64, f64)) -> Pos2 {
        self.origin + Vec2::new(x as f32, y as f32) * self.scale
    }

    pub fn to_mm(&self, p: Pos2) -> (f64, f64) {
        let v = (p - self.origin) / self.scale;
        (v.x as f64, v.y as f64)
    }
}

/// Index of the grid line nearest to `value`, if it is within half a pitch.
fn grid_index(value: f64, first: f64, pitch: f64, count: usize) -> Option<usize> {
    let i = ((value - first) / pitch + 0.5).floor();
    (i >= 0.0 && (i as usize) < count).then_some(i as usize)
}

/// The pattern cell `(row, col)` at this card position. Loop rows are not cells.
pub fn cell_at(d: &CardDimensions, mm: (f64, f64), pattern_rows: usize) -> Option<(usize, usize)> {
    let row = grid_index(mm.1, d.first_row_y, d.row_pitch, pattern_rows)?;
    let col = grid_index(mm.0, d.first_column_x, d.column_pitch, COLUMNS)?;
    Some((row, col))
}

/// All cells a straight pointer move from `a` to `b` crosses, in order, without repeats.
pub fn cells_on_segment(
    d: &CardDimensions,
    a: (f64, f64),
    b: (f64, f64),
    pattern_rows: usize,
) -> Vec<(usize, usize)> {
    let step = d.column_pitch.min(d.row_pitch) / 4.0;
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    let samples = ((length / step).ceil() as usize).max(1);
    let mut cells = Vec::new();
    for i in 0..=samples {
        let t = i as f64 / samples as f64;
        let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        if let Some(cell) = cell_at(d, p, pattern_rows)
            && !cells.contains(&cell)
        {
            cells.push(cell);
        }
    }
    cells
}

pub struct CanvasOutput {
    pub response: egui::Response,
    /// Pattern row under the pointer (anywhere across the card).
    pub hovered_row: Option<usize>,
}

/// Draws the card into all available space. `pattern` = the editable rows,
/// `card_rows` = all rows on the card (pattern + loop rows).
pub fn draw_card(
    ui: &mut egui::Ui,
    d: &CardDimensions,
    pattern: &[Row],
    card_rows: &[Row],
    splits: &[usize],
    zoom: f32,
    pan: Vec2,
) -> (CanvasOutput, View) {
    let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let total = card_rows.len();
    let length = card_length(d, total);
    let mut view = View::fit(d.width, length, response.rect);
    view.scale *= zoom;
    view.origin += pan;
    let px = |mm: f64| mm as f32 * view.scale;
    let hole_fill = ui.visuals().extreme_bg_color;

    // Card body: three convex parts, then the outline on top.
    let points: Vec<Pos2> = outline(d, total)
        .into_iter()
        .map(|p| view.to_screen(p))
        .collect();
    if points.len() == 16 {
        let top = vec![
            points[0], points[1], points[2], points[3], points[14], points[15],
        ];
        let middle = vec![points[13], points[4], points[5], points[12]];
        let bottom = vec![
            points[11], points[6], points[7], points[8], points[9], points[10],
        ];
        for part in [top, middle, bottom] {
            painter.add(Shape::convex_polygon(part, CARD_FILL, Stroke::NONE));
        }
    }
    painter.add(Shape::closed_line(points, Stroke::new(1.0, CARD_EDGE)));

    // Loop rows: a band behind them.
    let pattern_rows = pattern.len();
    if total > pattern_rows {
        let top = row_y(d, pattern_rows) - d.row_pitch / 2.0;
        let bottom = row_y(d, total - 1) + d.row_pitch / 2.0;
        let rect = Rect::from_min_max(
            view.to_screen((d.width - d.narrow_width, top)),
            view.to_screen((d.narrow_width, bottom)),
        );
        painter.rect_filled(rect, 0.0, LOOP_BAND);
    }

    for hole in fixed_holes(d, total) {
        painter.circle_filled(
            view.to_screen((hole.x, hole.y)),
            px(hole.diameter / 2.0),
            hole_fill,
        );
    }

    let hover_mm = response.hover_pos().map(|p| view.to_mm(p));
    let hovered_cell = hover_mm.and_then(|mm| cell_at(d, mm, pattern_rows));
    let radius = px(d.pattern_hole_diameter / 2.0);
    let font = FontId::proportional((px(d.row_pitch) * 0.6).clamp(8.0, 14.0));
    for (r, row) in card_rows.iter().enumerate() {
        let is_loop = r >= pattern_rows;
        let label_row = if is_loop { r - pattern_rows } else { r };
        let label_color = if is_loop {
            ui.visuals().weak_text_color()
        } else {
            ui.visuals().text_color()
        };
        painter.text(
            view.to_screen((0.0, row_y(d, r))) - Vec2::new(8.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            (label_row + 1).to_string(),
            font.clone(),
            label_color,
        );
        for (c, &on) in row.iter().enumerate() {
            let centre = view.to_screen((column_x(d, c), row_y(d, r)));
            match (on, is_loop) {
                (true, false) => painter.circle_filled(centre, radius, hole_fill),
                (true, true) => painter.circle_filled(centre, radius, LOOP_PUNCHED),
                (false, false) => {
                    painter.circle_stroke(centre, radius, Stroke::new(1.0, EMPTY_RING))
                }
                (false, true) => {
                    painter.circle_stroke(centre, radius, Stroke::new(1.0, LOOP_EMPTY_RING))
                }
            };
            if hovered_cell == Some((r, c)) {
                painter.circle_stroke(centre, radius + 2.0, Stroke::new(2.0, HOVER));
            }
        }
    }

    // Where the pattern goes onto the next card: a dashed line between the rows and the
    // card number at the right of the card.
    for (i, &start) in splits.iter().enumerate() {
        let y = row_y(d, start) - d.row_pitch / 2.0;
        let line = [view.to_screen((0.0, y)), view.to_screen((d.width, y))];
        painter.extend(Shape::dashed_line(&line, Stroke::new(1.5, SPLIT), 6.0, 4.0));
        painter.text(
            view.to_screen((d.width, y)) + Vec2::new(6.0, 0.0),
            egui::Align2::LEFT_CENTER,
            format!("Card {}", i + 2),
            FontId::proportional(12.0),
            SPLIT,
        );
    }

    let hovered_row = hover_mm.and_then(|(x, y)| {
        let inside = (0.0..=d.width).contains(&x);
        grid_index(y, d.first_row_y, d.row_pitch, pattern_rows).filter(|_| inside)
    });
    (
        CanvasOutput {
            response,
            hovered_row,
        },
        view,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::row_y;

    #[test]
    fn view_round_trip() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let v = View::fit(142.0, 141.0, area);
        let p = v.to_screen((21.5, 3.0));
        let (x, y) = v.to_mm(p);
        assert!((x - 21.5).abs() < 1e-3 && (y - 3.0).abs() < 1e-3);
    }

    #[test]
    fn view_fits_card_in_area() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let v = View::fit(142.0, 141.0, area);
        let bottom_right = v.to_screen((142.0, 141.0));
        assert!(area.contains(v.to_screen((0.0, 0.0))) && area.contains(bottom_right));
    }

    #[test]
    fn hit_testing() {
        let d = CardDimensions::default();
        assert_eq!(cell_at(&d, (21.5, 3.0), 24), Some((0, 0)));
        assert_eq!(cell_at(&d, (124.9, 3.0), 24), Some((0, 11)));
        assert_eq!(cell_at(&d, (16.9, 3.0), 24), None);
        assert_eq!(cell_at(&d, (21.5, 5.4), 24), Some((0, 0)));
        assert_eq!(cell_at(&d, (21.5, 5.6), 24), Some((1, 0)));
        assert_eq!(cell_at(&d, (21.5, row_y(&d, 24)), 24), None); // first loop row
    }

    #[test]
    fn fast_drag_has_no_gaps() {
        let d = CardDimensions::default();
        let cells = cells_on_segment(&d, (21.5, 3.0), (120.5, 3.0), 24);
        assert_eq!(cells, (0..12).map(|c| (0, c)).collect::<Vec<_>>());
    }
}
