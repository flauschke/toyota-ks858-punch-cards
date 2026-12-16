//! Text for the PDF: Windows-1252 encoding, Helvetica widths and line wrapping.

/// Glyph widths of Helvetica in 1/1000 em, indexed by Windows-1252 code. Source: Adobe
/// Helvetica AFM metrics (generated with reportlab). 0 = control or undefined code.
#[rustfmt::skip]
const HELVETICA_WIDTHS: [u16; 256] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 761,
    556, 0, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0,
    0, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 0, 500, 667,
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];

/// The same for Helvetica-Bold.
#[rustfmt::skip]
const HELVETICA_BOLD_WIDTHS: [u16; 256] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611,
    975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556,
    333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611,
    611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584, 761,
    556, 0, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0,
    0, 278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 0, 500, 667,
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 611, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
    611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
];

/// Characters 0x80–0x9F of Windows-1252 (undefined codes left out).
const WIN_ANSI_HIGH: [(char, u8); 27] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('ƒ', 0x83),
    ('„', 0x84),
    ('…', 0x85),
    ('†', 0x86),
    ('‡', 0x87),
    ('ˆ', 0x88),
    ('‰', 0x89),
    ('Š', 0x8A),
    ('‹', 0x8B),
    ('Œ', 0x8C),
    ('Ž', 0x8E),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('˜', 0x98),
    ('™', 0x99),
    ('š', 0x9A),
    ('›', 0x9B),
    ('œ', 0x9C),
    ('ž', 0x9E),
    ('Ÿ', 0x9F),
];

fn encode_char(c: char) -> u8 {
    match c {
        '\t' => b' ',
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u8,
        _ => WIN_ANSI_HIGH
            .iter()
            .find(|(ch, _)| *ch == c)
            .map_or(b'?', |&(_, b)| b),
    }
}

/// The text as Windows-1252 bytes (the PDF `WinAnsiEncoding`). Other characters give `?`.
pub fn encode_win_ansi(text: &str) -> Vec<u8> {
    text.chars().map(encode_char).collect()
}

/// Width of `text` in Helvetica (or Helvetica-Bold) at font size `size`, in the unit of `size`.
pub fn text_width(text: &str, size: f64, bold: bool) -> f64 {
    let widths = if bold {
        &HELVETICA_BOLD_WIDTHS
    } else {
        &HELVETICA_WIDTHS
    };
    let units: u32 = text
        .chars()
        .map(|c| u32::from(widths[encode_char(c) as usize]))
        .sum();
    f64::from(units) / 1000.0 * size
}

/// Splits `text` into lines no wider than `width`: at line breaks, then at spaces. A word
/// wider than `width` is broken between characters (at least one character per line).
pub fn wrap(text: &str, width: f64, size: f64, bold: bool) -> Vec<String> {
    let fits = |s: &str| text_width(s, size, bold) <= width;
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let joined = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if fits(&joined) {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            for c in word.chars() {
                line.push(c);
                if !fits(&line) && line.chars().count() > 1 {
                    line.pop();
                    lines.push(std::mem::take(&mut line));
                    line.push(c);
                }
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_maps_windows_1252() {
        assert_eq!(
            encode_win_ansi("Aä€–…\t"),
            vec![b'A', 0xE4, 0x80, 0x96, 0x85, b' ']
        );
    }

    #[test]
    fn encode_replaces_unsupported() {
        assert_eq!(encode_win_ansi("я😀′"), b"???".to_vec());
    }

    #[test]
    fn widths_from_helvetica_metrics() {
        assert_eq!(
            text_width("a W1ä€", 1000.0, false),
            556.0 + 278.0 + 944.0 + 556.0 + 556.0 + 556.0
        );
        assert!((text_width("W", 3.0, false) - 2.832).abs() < 1e-9);
    }

    #[test]
    fn bold_text_uses_bold_widths() {
        assert_eq!(text_width("il", 1000.0, true), 556.0);
        assert_eq!(text_width("il", 1000.0, false), 444.0);
        // Bold i and l are 278 units: 4 fit in 1200. Regular (222): 5 fit.
        assert_eq!(wrap("ilililil", 1200.0, 1000.0, true), vec!["ilil", "ilil"]);
        assert_eq!(
            wrap("ilililil", 1200.0, 1000.0, false),
            vec!["ilili", "lil"]
        );
    }

    #[test]
    fn wrap_at_spaces_and_newlines() {
        // "aaa" = 3 × 556 = 1668 units; at size 1000 a width of 4000 fits two words.
        assert_eq!(
            wrap("aaa aaa aaa\n\nb", 4000.0, 1000.0, false),
            vec!["aaa aaa", "aaa", "", "b"]
        );
    }

    #[test]
    fn wrap_breaks_long_words() {
        let lines = wrap("aaaaaaaaaa", 1700.0, 1000.0, false); // 3 "a" fit per line
        assert_eq!(lines, vec!["aaa", "aaa", "aaa", "a"]);
        assert_eq!(wrap("W", 1.0, 1000.0, false), vec!["W"]); // never loops forever
    }
}
