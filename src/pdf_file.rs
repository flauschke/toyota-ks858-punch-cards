//! A one-page PDF file, drawn in mm with the origin at the top left and y down.

use crate::pdf_text::encode_win_ansi;

/// PDF points per millimetre.
pub const PT_PER_MM: f64 = 72.0 / 25.4;

/// Bézier control distance for a quarter circle, as a fraction of the radius.
const KAPPA: f64 = 0.552_284_75;

/// One page and its content stream. All coordinates and sizes in mm, y down.
pub struct Page {
    width: f64,
    height: f64,
    content: Vec<u8>,
}

impl Page {
    pub fn new(width_mm: f64, height_mm: f64) -> Page {
        let mut page = Page {
            width: width_mm,
            height: height_mm,
            content: Vec::new(),
        };
        let s = num(PT_PER_MM);
        let h = num(height_mm * PT_PER_MM);
        page.op(&format!("q {s} 0 0 -{s} 0 {h} cm"));
        page
    }

    /// Stroke colour, 0 = black, 1 = white.
    pub fn stroke_gray(&mut self, gray: f64) {
        self.op(&format!("{} G", num(gray)));
    }

    /// Fill colour (also used for text), 0 = black, 1 = white.
    pub fn fill_gray(&mut self, gray: f64) {
        self.op(&format!("{} g", num(gray)));
    }

    pub fn line_width(&mut self, mm: f64) {
        self.op(&format!("{} w", num(mm)));
    }

    /// Closed, stroked path through `points`.
    pub fn polygon(&mut self, points: &[(f64, f64)]) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        self.op(&format!("{} {} m", num(first.0), num(first.1)));
        for p in rest {
            self.op(&format!("{} {} l", num(p.0), num(p.1)));
        }
        self.op("s");
    }

    /// Stroked straight line.
    pub fn line(&mut self, from: (f64, f64), to: (f64, f64)) {
        self.op(&format!(
            "{} {} m {} {} l S",
            num(from.0),
            num(from.1),
            num(to.0),
            num(to.1)
        ));
    }

    /// Circle from four Bézier curves: filled, or stroked.
    pub fn circle(&mut self, (cx, cy): (f64, f64), diameter: f64, filled: bool) {
        let r = diameter / 2.0;
        let k = KAPPA * r;
        self.op(&format!("{} {} m", num(cx + r), num(cy)));
        let curves = [
            (cx + r, cy + k, cx + k, cy + r, cx, cy + r),
            (cx - k, cy + r, cx - r, cy + k, cx - r, cy),
            (cx - r, cy - k, cx - k, cy - r, cx, cy - r),
            (cx + k, cy - r, cx + r, cy - k, cx + r, cy),
        ];
        for (x1, y1, x2, y2, x3, y3) in curves {
            self.op(&format!(
                "{} {} {} {} {} {} c",
                num(x1),
                num(y1),
                num(x2),
                num(y2),
                num(x3),
                num(y3)
            ));
        }
        self.op(if filled { "f" } else { "s" });
    }

    /// One line of Helvetica text (bold: Helvetica-Bold) in the fill colour.
    pub fn text(&mut self, x: f64, baseline_y: f64, size: f64, bold: bool, text: &str) {
        let font = if bold { "F2" } else { "F1" };
        // The -1 in the text matrix undoes the y flip of the page, so text stands upright.
        let start = format!(
            "BT /{font} {} Tf 1 0 0 -1 {} {} Tm ",
            num(size),
            num(x),
            num(baseline_y)
        );
        self.content.extend_from_slice(start.as_bytes());
        self.content.extend(pdf_string(text));
        self.content.extend_from_slice(b" Tj ET\n");
    }

    /// The complete PDF file.
    pub fn finish(mut self, title: &str) -> Vec<u8> {
        self.op("Q");
        let (w, h) = (num(self.width * PT_PER_MM), num(self.height * PT_PER_MM));
        let font = |name: &str| {
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
            )
            .into_bytes()
        };
        let mut stream = format!("<< /Length {} >>\nstream\n", self.content.len()).into_bytes();
        stream.extend_from_slice(&self.content);
        stream.extend_from_slice(b"endstream");
        let mut info = b"<< /Title ".to_vec();
        info.extend(pdf_string(title));
        info.extend_from_slice(b" /Producer (knitting-punch-cards) >>");
        let objects: [Vec<u8>; 7] = [
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] \
                 /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> /Contents 4 0 R >>"
            )
            .into_bytes(),
            stream,
            font("Helvetica"),
            font("Helvetica-Bold"),
            info,
        ];

        let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::with_capacity(objects.len());
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for offset in offsets {
            tail.push_str(&format!("{offset:010} 00000 n \n"));
        }
        tail.push_str(&format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        ));
        out.extend_from_slice(tail.as_bytes());
        out
    }

    fn op(&mut self, op: &str) {
        self.content.extend_from_slice(op.as_bytes());
        self.content.push(b'\n');
    }
}

/// A PDF literal string `( … )` in Windows-1252, with `\`, `(` and `)` escaped.
fn pdf_string(text: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for b in encode_win_ansi(text) {
        if matches!(b, b'\\' | b'(' | b')') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b')');
    out
}

/// A number for the content stream: at most 4 decimals, no exponent, no trailing zeros.
fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut p = Page::new(210.0, 297.0);
        p.line_width(0.2);
        p.circle((10.0, 10.0), 4.0, true);
        p.polygon(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        p.text(20.0, 20.0, 3.0, false, "Row (1) \\ ä");
        p.finish("heart (v2).txt")
    }

    #[test]
    fn page_size_in_points() {
        let doc = lopdf::Document::load_mem(&sample()).unwrap();
        let page = doc.get_dictionary(doc.get_pages()[&1]).unwrap();
        let mb: Vec<f64> = page
            .get(b"MediaBox")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o.as_float_f64().unwrap())
            .collect();
        assert!((mb[2] - 595.2756).abs() < 0.01 && (mb[3] - 841.8898).abs() < 0.01);
    }

    #[test]
    fn xref_offsets_point_at_objects() {
        let bytes = sample();
        let text = String::from_utf8_lossy(&bytes);
        let xref = text.rfind("xref\n").unwrap();
        for (i, line) in text[xref..].lines().skip(3).take(7).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            // Lossy decoding keeps byte offsets only while all bytes before are ASCII
            // or replaced 1:1; check on the raw bytes instead.
            let expected = format!("{} 0 obj", i + 1);
            assert!(
                bytes[offset..].starts_with(expected.as_bytes()),
                "object {}",
                i + 1
            );
        }
    }

    #[test]
    fn strings_are_escaped() {
        let bytes = sample();
        let needle = b"(Row \\(1\\) \\\\ \xE4) Tj";
        assert!(bytes.windows(needle.len()).any(|w| w == needle));
        let doc = lopdf::Document::load_mem(&bytes).unwrap();
        let content = doc.get_page_content(doc.get_pages()[&1]);
        let ops = lopdf::content::Content::decode(&content)
            .unwrap()
            .operations;
        assert_eq!(ops.iter().filter(|o| o.operator == "f").count(), 1);
        assert_eq!(ops.iter().filter(|o| o.operator == "Tj").count(), 1);
    }

    #[test]
    fn numbers_have_no_exponent() {
        assert_eq!(num(0.0000001), "0");
        assert_eq!(num(2.834645669), "2.8346");
        assert_eq!(num(-5.5), "-5.5");
        assert_eq!(num(3.0), "3");
        assert_eq!(num(100.0), "100");
        assert_eq!(num(-0.00001), "0");
    }
}
