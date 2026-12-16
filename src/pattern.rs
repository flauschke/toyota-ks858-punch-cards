//! The pattern grid and its plain-text file format.

use std::path::PathBuf;

use crate::geometry::{COLUMNS, LOOP_ROWS, MIN_PATTERN_ROWS};

/// One card row: `true` = hole.
pub type Row = [bool; COLUMNS];

/// The pattern rows the user edits (loop rows are not stored).
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    rows: Vec<Row>,
}

impl Pattern {
    /// Empty pattern with at least `MIN_PATTERN_ROWS` rows.
    pub fn new(rows: usize) -> Self {
        Self {
            rows: vec![[false; COLUMNS]; rows.max(MIN_PATTERN_ROWS)],
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn get(&self, row: usize, col: usize) -> bool {
        self.rows
            .get(row)
            .and_then(|r| r.get(col))
            .copied()
            .unwrap_or(false)
    }

    /// Sets one cell. Out of range: no change.
    pub fn set(&mut self, row: usize, col: usize, value: bool) {
        if let Some(cell) = self.rows.get_mut(row).and_then(|r| r.get_mut(col)) {
            *cell = value;
        }
    }

    /// Changes the row count at the bottom, within `MIN_PATTERN_ROWS..=max`.
    pub fn resize(&mut self, rows: usize, max: usize) {
        let rows = rows.min(max).max(MIN_PATTERN_ROWS);
        self.rows.resize(rows, [false; COLUMNS]);
    }

    /// Inserts an empty row before `at`. `false` (no change) if the pattern is at `max`.
    pub fn insert_row(&mut self, at: usize, max: usize) -> bool {
        if self.rows.len() >= max {
            return false;
        }
        self.rows.insert(at.min(self.rows.len()), [false; COLUMNS]);
        true
    }

    /// Deletes row `at`. `false` (no change) at `MIN_PATTERN_ROWS` or out of range.
    pub fn delete_row(&mut self, at: usize) -> bool {
        if self.rows.len() <= MIN_PATTERN_ROWS || at >= self.rows.len() {
            return false;
        }
        self.rows.remove(at);
        true
    }

    pub fn clear(&mut self) {
        self.rows.fill([false; COLUMNS]);
    }

    /// The rows on the card: the pattern, plus copies of rows 1–4 with `with_loop`.
    pub fn card_rows(&self, with_loop: bool) -> Vec<Row> {
        let mut rows = self.rows.clone();
        if with_loop {
            rows.extend_from_slice(&self.rows[..LOOP_ROWS.min(self.rows.len())]);
        }
        rows
    }
}

/// File extension of pattern files (without the dot). Older files may end in `.txt`.
pub const PATTERN_EXTENSION: &str = "punch";

/// `path` with `.punch` added when it has no extension (a save dialog may return a bare name).
pub fn with_pattern_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension(PATTERN_EXTENSION)
    }
}

const FILE_HEADER: &str = "# KS858 punch card pattern, X = hole";
const NOTE_PREFIX: &str = "# Note:";

/// A pattern file as read from disk.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedPattern {
    pub pattern: Pattern,
    /// Free text, lines joined with `\n`. Empty if the file has no notes.
    pub notes: String,
    /// `true` when empty rows were added to reach `MIN_PATTERN_ROWS`.
    pub padded: bool,
}

/// Text file: a header comment, one `# Note:` line per notes line, then one line per
/// row, `X` = hole, `.` = no hole.
pub fn format_pattern(p: &Pattern, notes: &str) -> String {
    let mut text = String::from(FILE_HEADER);
    text.push('\n');
    if !notes.is_empty() {
        for line in notes.lines() {
            let line = line.trim_end();
            text.push_str(NOTE_PREFIX);
            if !line.is_empty() {
                text.push(' ');
                text.push_str(line);
            }
            text.push('\n');
        }
    }
    for row in p.rows() {
        text.extend(row.iter().map(|&on| if on { 'X' } else { '.' }));
        text.push('\n');
    }
    text
}

/// Reads a pattern file. Blank lines and lines starting with `#` are ignored, except
/// `# Note:` lines, which give the notes.
pub fn parse_pattern(text: &str) -> Result<ParsedPattern, String> {
    // Editors on Windows may start the file with a UTF-8 byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut notes = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if let Some(note) = line.trim_start().strip_prefix(NOTE_PREFIX) {
            let note = note.strip_prefix(' ').unwrap_or(note);
            notes.push(note.trim_end());
            continue;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let number = index + 1;
        let count = line.chars().count();
        if count != COLUMNS {
            return Err(format!(
                "line {number}: expected {COLUMNS} characters, got {count}"
            ));
        }
        let mut row = [false; COLUMNS];
        for (cell, ch) in row.iter_mut().zip(line.chars()) {
            *cell = match ch {
                'X' | 'x' => true,
                '.' => false,
                other => return Err(format!("line {number}: invalid character '{other}'")),
            };
        }
        rows.push(row);
    }
    parsed_from_rows(rows, notes.join("\n"))
}

/// A pattern read from a file. Adds empty rows to reach `MIN_PATTERN_ROWS`.
pub(crate) fn parsed_from_rows(mut rows: Vec<Row>, notes: String) -> Result<ParsedPattern, String> {
    if rows.is_empty() {
        return Err("file contains no pattern rows".into());
    }
    let padded = rows.len() < MIN_PATTERN_ROWS;
    if padded {
        rows.resize(MIN_PATTERN_ROWS, [false; COLUMNS]);
    }
    Ok(ParsedPattern {
        pattern: Pattern { rows },
        notes,
        padded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_extension_is_added_only_when_missing() {
        assert_eq!(
            with_pattern_extension(PathBuf::from("/x/heart")),
            PathBuf::from("/x/heart.punch")
        );
        assert_eq!(
            with_pattern_extension(PathBuf::from("/x/heart.punch")),
            PathBuf::from("/x/heart.punch")
        );
        assert_eq!(
            with_pattern_extension(PathBuf::from("/x/old.txt")),
            PathBuf::from("/x/old.txt")
        );
        assert_eq!(PATTERN_EXTENSION, "punch");
    }

    #[test]
    fn new_respects_minimum() {
        assert_eq!(Pattern::new(24).len(), 24);
        assert_eq!(Pattern::new(5).len(), 12);
    }

    #[test]
    fn set_get_and_loop_rows() {
        let mut p = Pattern::new(12);
        p.set(0, 0, true);
        p.set(3, 11, true);
        p.set(99, 0, true);
        assert!(p.get(0, 0) && p.get(3, 11));
        let c = p.card_rows(true);
        assert_eq!(c.len(), 16);
        assert_eq!(&c[12..16], &p.rows()[0..4]);
        assert_eq!(p.card_rows(false), p.rows().to_vec());
    }

    #[test]
    fn resize_clamps_and_keeps_top_rows() {
        let mut p = Pattern::new(24);
        p.set(0, 5, true);
        p.set(23, 5, true);
        p.resize(30, 53);
        assert_eq!(p.len(), 30);
        p.resize(5, 53);
        assert_eq!(p.len(), 12);
        assert!(p.get(0, 5));
        p.resize(80, 53);
        assert_eq!(p.len(), 53);
        assert!(!p.get(23, 5));
    }

    #[test]
    fn insert_and_delete_rows() {
        let mut p = Pattern::new(12);
        p.set(0, 0, true);
        assert!(p.insert_row(0, 53));
        assert_eq!(p.len(), 13);
        assert!(!p.get(0, 0) && p.get(1, 0));
        assert!(p.delete_row(0));
        assert!(!p.delete_row(0)); // at minimum
        let mut full = Pattern::new(53);
        assert!(!full.insert_row(0, 53));
    }

    #[test]
    fn file_round_trip() {
        let mut p = Pattern::new(14);
        p.set(0, 0, true);
        p.set(13, 11, true);
        let text = format_pattern(&p, "");
        assert_eq!(text.lines().nth(1), Some("X..........."));
        let parsed = parse_pattern(&text).unwrap();
        assert_eq!(parsed.pattern, p);
        assert!(!parsed.padded);
    }

    #[test]
    fn parse_tolerates_hand_edited_files() {
        let text = "# comment\r\n  x...........  \r\n\r\n............\r\n";
        let parsed = parse_pattern(text).unwrap();
        let p = parsed.pattern;
        assert!(parsed.padded);
        assert_eq!(p.len(), 12);
        assert!(p.get(0, 0) && !p.get(1, 0));
    }

    #[test]
    fn parse_accepts_utf8_bom() {
        let text = "\u{feff}# KS858 punch card pattern, X = hole\nX...........\n";
        let p = parse_pattern(text).unwrap().pattern;
        assert!(p.get(0, 0));
    }

    #[test]
    fn notes_round_trip() {
        let p = Pattern::new(12);
        let notes = "Main yarn grey\n\n  Tension 6 (Mütze)\nX...........";
        let text = format_pattern(&p, notes);
        assert!(text.contains("# Note: Main yarn grey\n# Note:\n# Note:   Tension 6 (Mütze)\n"));
        let parsed = parse_pattern(&text).unwrap();
        assert_eq!(parsed.pattern, p);
        assert_eq!(parsed.notes, notes);
        assert!(!parsed.padded);
    }

    #[test]
    fn other_comments_are_not_notes() {
        let parsed = parse_pattern("# comment\n#Note: no\n# Note: yes\nX...........\n").unwrap();
        assert_eq!(parsed.notes, "yes");
    }

    #[test]
    fn empty_notes_write_no_note_lines() {
        assert!(!format_pattern(&Pattern::new(12), "").contains("# Note"));
    }

    #[test]
    fn parse_errors() {
        assert_eq!(
            parse_pattern("X..X\n"),
            Err("line 1: expected 12 characters, got 4".into())
        );
        assert_eq!(
            parse_pattern("# c\nX..........Y\n"),
            Err("line 2: invalid character 'Y'".into())
        );
        assert_eq!(
            parse_pattern("# only\n"),
            Err("file contains no pattern rows".into())
        );
    }
}
