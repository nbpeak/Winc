use std::collections::BTreeMap;

use crate::width::cells;

#[derive(Default)]
pub(super) struct Storage {
    parts: BTreeMap<usize, Part>,
    pub cells: usize,
    pub bytes: usize,
}

struct Part {
    cells: usize,
    text: String,
}

impl Storage {
    fn insert(&mut self, start: usize, cells: usize, text: String) {
        if cells == 0 {
            return;
        }
        self.cells += cells;
        self.bytes += text.len();
        self.parts.insert(start, Part { cells, text });
    }

    pub fn write(&mut self, offset: usize, values: Vec<String>) -> bool {
        let count = values.len();
        let text = values.concat();
        if self
            .parts
            .get(&offset)
            .is_some_and(|part| part.cells == count && part.text == text)
        {
            return false;
        }
        let end = offset + count;
        let mut overlapping: Vec<usize> = self
            .parts
            .range(offset..end)
            .map(|(&start, _)| start)
            .collect();
        if let Some((&start, part)) = self.parts.range(..offset).next_back()
            && start + part.cells > offset
        {
            overlapping.insert(0, start);
        }
        let mut old = String::new();
        let mut covered = 0;
        for start in &overlapping {
            let part = &self.parts[start];
            let a = offset.saturating_sub(*start);
            let b = (end - *start).min(part.cells);
            covered += b - a;
            old.push_str(&slice(&part.text, a, b));
        }
        if covered == count && old == text {
            return false;
        }
        for start in overlapping {
            let part = self.parts.remove(&start).unwrap();
            self.cells -= part.cells;
            self.bytes -= part.text.len();
            if start < offset {
                self.insert(start, offset - start, slice(&part.text, 0, offset - start));
            }
            if start + part.cells > end {
                self.insert(
                    end,
                    start + part.cells - end,
                    slice(&part.text, end - start, part.cells),
                );
            }
        }
        self.insert(offset, count, text);
        count > 0
    }

    pub fn blank(&self) -> bool {
        self.parts
            .values()
            .all(|part| part.text.trim_matches(' ').is_empty())
    }

    pub fn text(&self, offset: usize) -> String {
        let mut text = String::new();
        let mut cursor = offset;
        for (&start, part) in &self.parts {
            if start + part.cells <= offset {
                continue;
            }
            if start > cursor {
                text.extend(std::iter::repeat_n(' ', start - cursor));
            }
            if start < offset {
                text.push_str(&slice(&part.text, offset - start, part.cells));
            } else {
                text.push_str(&part.text);
            }
            cursor = start + part.cells;
        }
        text.trim_end_matches(' ').to_owned()
    }
}

fn slice(text: &str, from: usize, to: usize) -> String {
    let mut col = 0;
    let mut output = String::new();
    for (ch, width) in cells(text) {
        if width == 0 {
            if col > from && col <= to {
                output.push(ch);
            }
        } else if col >= from && col + width <= to {
            output.push(ch);
        } else if col < to && col + width > from {
            output.extend(std::iter::repeat_n(
                ' ',
                (col + width).min(to) - col.max(from),
            ));
        }
        col += width;
    }
    output
}
