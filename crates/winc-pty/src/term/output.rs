use super::Emulator;
use crate::output::OutputRef;
use crate::protocol::Attrs;
use crate::width::cells;

impl Emulator {
    pub(super) fn capture_output_row(&mut self, index: usize) {
        let row = &self.primary.rows[index];
        let reference = row.output;
        if reference.id == 0 || !self.output.captures(reference.id) {
            return;
        }
        let line = row.to_line();
        let mut values = Vec::new();
        let mut col = 0;
        let mut run = 0;
        for (ch, width) in cells(&line.text) {
            while run + 1 < line.runs.len() && usize::from(line.runs[run + 1].start) <= col {
                run += 1;
            }
            let attrs = line
                .runs
                .get(run)
                .map_or(Attrs::default(), |r| r.style.attrs);
            if col >= usize::from(reference.start) && col < usize::from(reference.end) {
                if width == 0 {
                    if !attrs.has(Attrs::HIDDEN)
                        && let Some(last) = values
                            .iter_mut()
                            .rev()
                            .find(|s: &&mut String| !s.is_empty())
                    {
                        last.push(ch);
                    }
                } else if !attrs.has(Attrs::FILLER) {
                    values.push(if attrs.has(Attrs::HIDDEN) {
                        " ".to_owned()
                    } else {
                        ch.to_string()
                    });
                    values.extend((1..width).map(|_| String::new()));
                }
            }
            col += width;
        }
        let expected = usize::from(reference.end.saturating_sub(reference.start));
        if !row.wrapped {
            values.resize(expected, " ".to_owned());
        }
        self.output
            .update(reference.id, reference.offset as usize, values);
    }

    pub(super) fn capture_output(&mut self) {
        if !self.alt {
            for index in 0..self.primary.rows.len() {
                self.capture_output_row(index);
            }
        }
    }

    pub(super) fn suspend_output(&mut self) {
        self.capture_output();
        let ids: Vec<_> = self
            .primary
            .rows
            .iter()
            .map(|row| row.output.id)
            .filter(|id| *id != 0)
            .collect();
        if self.output.suspend(ids.into_iter()) {
            for (index, row) in self.primary.rows.iter_mut().enumerate() {
                if row.output.id != 0 && !self.output.contains(row.output.id) {
                    row.output = OutputRef::default();
                    // Output metadata and frames have independent credits. Publish the
                    // invalidated references even when a query did not change any cells.
                    self.damage.row(index);
                }
            }
        }
    }

    pub(super) fn output_newline(&mut self) {
        if self.alt {
            return;
        }
        let cursor = self.cursor();
        if self.primary.rows[cursor.row].output.id == 0
            && let Some(id) = self.output.line()
        {
            self.primary.rows[cursor.row].output = OutputRef {
                id,
                start: cursor.col as u16,
                end: cursor.col as u16,
                ..OutputRef::default()
            };
        }
        self.capture_output_row(cursor.row);
        self.output.newline();
    }

    pub(super) fn write_char(&mut self, ch: char) {
        let before = self.cursor();
        let previous = self
            .primary
            .rows
            .get(before.row)
            .map(|row| row.output)
            .unwrap_or_default();
        let mut cluster = self.cluster;
        let step = cluster.next(ch);
        let width = match step {
            super::width::Step::Advance(width) => width,
            _ => 0,
        };
        let widening = step == super::width::Step::Widen;
        let wrapping = !self.alt
            && self.autowrap
            && ((width > 0 && (before.pending_wrap || before.col + width > self.cols))
                || widening && before.pending_wrap && self.cols >= 2);
        let id = if self.alt || !self.autowrap || self.insert {
            None
        } else {
            self.output.line()
        };
        let empty = id.is_some_and(|id| previous.id != id)
            && !self.alt
            && self.primary.rows[before.row].content_len() == 0;
        if wrapping {
            self.capture_output_row(before.row);
        }
        self.write_char_grid(ch);
        let Some(id) = id else { return };
        let cursor = self.cursor();
        let row = &mut self.primary.rows[cursor.row];
        if row.output.id != id {
            row.output = OutputRef {
                id,
                offset: if wrapping && previous.id == id {
                    previous.offset.saturating_add(
                        u64::from(previous.end.saturating_sub(previous.start))
                            .saturating_sub(u64::from(widening)),
                    )
                } else {
                    0
                },
                start: if wrapping || empty {
                    0
                } else {
                    before.col as u16
                },
                end: 0,
            };
        }
        row.output.end = row.output.end.max(if cursor.pending_wrap {
            self.cols
        } else {
            cursor.col
        } as u16);
    }
}
