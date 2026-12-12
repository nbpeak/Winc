use std::ops::Range;

use cpui_render::Rect;
use ropey::Rope;

const CHUNK: usize = 1024;

#[derive(Default)]
pub(crate) struct TextView {
    pub text: Rope,
    pub rows: usize,
    pub anchor: usize,
    pub head: usize,
    pub scroll: f64,
    pub horizontal: f32,
    pub width: f32,
    pub visible: Vec<Row>,
    long: Vec<LongLine>,
}

struct LongLine {
    line: usize,
    row: usize,
    chunks: usize,
}

pub(crate) struct Row {
    pub rect: Rect,
    pub range: Range<usize>,
    pub stops: Vec<(usize, f32)>,
}

impl TextView {
    pub fn new(text: &str) -> Self {
        let text = Rope::from_str(text);
        let mut long = Vec::new();
        let mut rows = 0;
        for (line, slice) in text.lines().enumerate() {
            let mut end = slice.len_chars();
            while end > 0 && matches!(slice.char(end - 1), '\r' | '\n') {
                end -= 1;
            }
            let chunks = end.div_ceil(CHUNK).max(1);
            if chunks > 1 {
                long.push(LongLine {
                    line,
                    row: rows,
                    chunks,
                });
            }
            rows += chunks;
        }
        Self {
            text,
            rows,
            long,
            ..Default::default()
        }
    }

    pub fn range(&self, row: usize) -> Range<usize> {
        let row = row.min(self.rows.saturating_sub(1));
        let previous = self
            .long
            .partition_point(|line| line.row <= row)
            .checked_sub(1)
            .map(|at| &self.long[at]);
        let (line, chunk) = match previous {
            Some(long) if row < long.row + long.chunks => (long.line, row - long.row),
            Some(long) => (long.line + row - long.row - long.chunks + 1, 0),
            None => (row, 0),
        };
        let line = line.min(self.text.len_lines().saturating_sub(1));
        let slice = self.text.line(line);
        let start = self.text.line_to_char(line);
        let mut length = slice.len_chars();
        while length > 0 && matches!(slice.char(length - 1), '\r' | '\n') {
            length -= 1;
        }
        let offset = (chunk * CHUNK).min(length);
        start + offset..start + (offset + CHUNK).min(length)
    }

    pub fn row_of(&self, at: usize) -> usize {
        let at = at.min(self.text.len_chars());
        let line = self.text.char_to_line(at);
        let offset = at - self.text.line_to_char(line);
        let previous = self
            .long
            .partition_point(|entry| entry.line <= line)
            .checked_sub(1)
            .map(|index| &self.long[index]);
        match previous {
            Some(long) if long.line == line => long.row + (offset / CHUNK).min(long.chunks - 1),
            Some(long) => long.row + long.chunks + line - long.line - 1,
            None => line,
        }
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn position(&self, x: f32, y: f32) -> Option<usize> {
        let row = self.visible.iter().min_by(|a, b| {
            let distance = |rect: Rect| {
                if y < rect.y {
                    rect.y - y
                } else if y > rect.bottom() {
                    y - rect.bottom()
                } else {
                    0.0
                }
            };
            distance(a.rect).total_cmp(&distance(b.rect))
        })?;
        let stop = row
            .stops
            .iter()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))?;
        Some(stop.0.clamp(row.range.start, row.range.end))
    }

    pub fn select(&mut self, at: usize, extend: bool) {
        self.head = at.min(self.text.len_chars());
        if !extend {
            self.anchor = self.head;
        }
    }

    pub fn select_line(&mut self) {
        let line = self.text.char_to_line(self.head);
        self.anchor = self.text.line_to_char(line);
        self.head = self
            .text
            .line_to_char((line + 1).min(self.text.len_lines()));
    }

    pub fn selected_text(&self) -> String {
        self.text.slice(self.selection()).to_string()
    }
}
