use std::borrow::Cow;
use std::collections::BTreeMap;
use std::rc::Rc;

use winc_pty::output::{OutputBatch, OutputLine};
use winc_pty::protocol::{Line, Marks, Modes, Run, Style};
use winc_pty::width::cells;

use super::{Point, TermTab, ViewRow};

#[cfg(test)]
mod tests;

pub(crate) const READING_GUTTER: usize = 6;

pub(crate) struct Reading {
    pub lines: BTreeMap<u64, OutputLine>,
    pub wrap: bool,
    pub line_numbers: bool,
    pub horizontal: usize,
    pub sequence: u64,
    pub generation: u64,
    pub limited: bool,
    pub interactive: bool,
    pub tracked: bool,
    pub(super) projected: Rc<Vec<Projection>>,
    masked: BTreeMap<u64, (usize, usize)>,
}

pub(super) struct Projection {
    pub(super) id: u64,
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) slices: Vec<(usize, usize)>,
    pub(super) sources: Vec<(u64, usize)>,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            lines: BTreeMap::new(),
            wrap: true,
            line_numbers: true,
            horizontal: 0,
            sequence: 0,
            generation: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
            limited: false,
            interactive: false,
            tracked: false,
            projected: Rc::default(),
            masked: BTreeMap::new(),
        }
    }
}

impl Reading {
    pub fn apply(&mut self, batch: &OutputBatch) {
        if batch.sequence <= self.sequence {
            return;
        }
        self.sequence = batch.sequence;
        self.limited = batch.limited;
        self.interactive = batch.interactive;
        self.tracked = batch.tracked;
        for line in &batch.lines {
            self.lines.insert(line.id, line.clone());
        }
        self.lines.retain(|id, _| *id >= batch.first);
        for id in batch.removed.iter().chain(&batch.withdrawn) {
            self.lines.remove(id);
        }
    }
}

impl TermTab {
    pub fn rebuild_reading(&mut self) {
        let anchor = (self.scroll > 0)
            .then(|| self.row_at(self.view_top()))
            .flatten();
        let width = usize::from(self.size.cols)
            .saturating_sub(READING_GUTTER)
            .max(2);
        let mut projected = Vec::new();
        let mut masked = BTreeMap::new();
        if self.reading.line_numbers && !self.modes.has(Modes::ALT_SCREEN) {
            for line in self.reading.lines.values() {
                let (Some(first), Some(last)) = (line.spans.first(), line.spans.last()) else {
                    continue;
                };
                if !line.trusted
                    || line.truncated
                    || first.reference.start != 0
                    || first.row < self.history.0
                    // A frame can arrive before its independently credited OutputBatch.
                    // Never mask freshly redrawn grid rows with stale output metadata.
                    || line.spans.iter().any(|span| {
                        self.line(span.row)
                            .is_some_and(|row| row.output != span.reference)
                    })
                {
                    continue;
                }
                let shared = self.line(last.row).is_some_and(|row| {
                    row.marks.flags & Marks::PROMPT != 0 && row.output.id == line.id
                });
                let end = last.row + u64::from(!shared);
                if shared {
                    masked.insert(last.row, (0, usize::from(last.reference.end)));
                }
                let from = first.reference.offset as usize;
                let mut slices = Vec::new();
                let (mut col, mut start) = (from, from);
                for (_, count) in cells(&line.text) {
                    if col >= from && self.reading.wrap && count > 0 && col + count > start + width
                    {
                        slices.push((start, col));
                        start = col;
                    }
                    col += count;
                }
                if !line.complete {
                    col = col.max(
                        last.reference.offset as usize
                            + usize::from(last.reference.end.saturating_sub(last.reference.start)),
                    );
                    while self.reading.wrap && col > start + width {
                        slices.push((start, start + width));
                        start += width;
                    }
                }
                slices.push((start, col.max(start)));
                if !line.complete && self.reading.wrap && col.saturating_sub(start) == width {
                    let row = self.history.1 + u64::from(self.cursor.row);
                    let caret = line.spans.iter().find(|span| span.row == row).map(|span| {
                        span.reference.offset as usize
                            + usize::from(self.cursor.col.saturating_sub(span.reference.start))
                    });
                    if caret == Some(col) {
                        slices.push((col, col));
                    }
                }
                let sources = line
                    .spans
                    .iter()
                    .map(|span| (span.row, span.reference.offset as usize))
                    .collect();
                projected.push(Projection {
                    id: line.id,
                    start: first.row,
                    end,
                    slices,
                    sources,
                });
            }
        }
        projected.sort_by_key(|p| (p.start, p.id));
        let mut previous = self.history.0;
        projected.retain(|p| {
            let keep = p.start >= previous;
            if keep {
                previous = p.end;
            }
            keep
        });
        self.reading.projected = Rc::new(projected);
        self.reading.masked = masked;
        if let Some(anchor) = anchor {
            let target = match anchor {
                ViewRow::Output(id, from, _) => self.layout().output_display(id, from),
                other => Some(self.display_of(other.line(self))),
            };
            if let Some(display) = target {
                self.scroll = self
                    .layout()
                    .end
                    .saturating_sub(display + self.grid_rows() as u64)
                    as usize;
            }
        }
        self.clamp_scroll();
    }

    pub fn toggle_line_numbers(&mut self) {
        self.reading.line_numbers = !self.reading.line_numbers;
        self.rebuild_reading();
    }

    pub fn toggle_output_wrap(&mut self) {
        self.reading.wrap = !self.reading.wrap;
        self.reading.horizontal = 0;
        self.rebuild_reading();
    }

    pub fn output_cursor(&self, id: u64, from: usize, to: usize) -> Option<usize> {
        let point = Point {
            line: self.history.1 + u64::from(self.cursor.row),
            col: usize::from(self.cursor.col),
        };
        let (found, col) = self.logical_point(point)?;
        let output = self.reading.lines.get(&id)?;
        let last = output.spans.last().map(|span| {
            span.reference.offset as usize
                + usize::from(span.reference.end.saturating_sub(span.reference.start))
        })?;
        (found == id && col >= from && (col < to || col == to && to >= last)).then(|| col - from)
    }

    pub fn output_display(&self, point: Point) -> Option<u64> {
        let (id, col) = self.logical_point(point)?;
        self.layout().output_display(id, col)
    }

    fn logical_point(&self, point: Point) -> Option<(u64, usize)> {
        self.reading.lines.values().find_map(|output| {
            output.spans.iter().find_map(|span| {
                let r = span.reference;
                (span.row == point.line
                    && point.col >= usize::from(r.start)
                    && point.col <= usize::from(r.end))
                .then_some((
                    output.id,
                    r.offset as usize + point.col.saturating_sub(usize::from(r.start)),
                ))
            })
        })
    }

    pub fn reveal_output(&mut self, point: Point) {
        let Some((id, col)) = self.logical_point(point) else {
            return;
        };
        if let Some(display) = self.layout().output_display(id, col) {
            let rows = self.grid_rows() as u64;
            let top = self.view_top();
            if display < top + u64::from(self.sticky().is_some()) || display >= top + rows {
                self.scroll = self
                    .layout()
                    .end
                    .saturating_sub(rows)
                    .saturating_sub(display.saturating_sub(rows / 3))
                    as usize;
                self.scroll_frac = 0.0;
            }
            if !self.reading.wrap {
                let base = self.reading.lines[&id]
                    .spans
                    .first()
                    .map_or(0, |span| span.reference.offset as usize);
                let col = col.saturating_sub(base);
                let width = usize::from(self.size.cols)
                    .saturating_sub(READING_GUTTER)
                    .max(1);
                if col < self.reading.horizontal || col >= self.reading.horizontal + width {
                    self.reading.horizontal = col.saturating_sub(width / 3);
                }
            }
        }
    }

    pub fn output_point(&self, id: u64, col: usize) -> Option<Point> {
        let output = self.reading.lines.get(&id)?;
        let span = output
            .spans
            .iter()
            .rev()
            .find(|span| span.reference.offset as usize <= col)
            .or(output.spans.first())?;
        let reference = span.reference;
        Some(Point {
            line: span.row,
            col: usize::from(reference.start)
                + col
                    .saturating_sub(reference.offset as usize)
                    .min(usize::from(reference.end.saturating_sub(reference.start))),
        })
    }

    pub fn output_range(
        &self,
        id: u64,
        from: usize,
        to: usize,
        start: Point,
        end: Point,
    ) -> Option<(usize, usize)> {
        let output = self.reading.lines.get(&id)?;
        let mut range: Option<(usize, usize)> = None;
        for span in &output.spans {
            if span.row < start.line || span.row > end.line {
                continue;
            }
            let r = span.reference;
            let a = if span.row == start.line {
                start.col.max(usize::from(r.start))
            } else {
                usize::from(r.start)
            };
            let b = if span.row == end.line {
                end.col.min(usize::from(r.end))
            } else {
                usize::from(r.end)
            };
            if a > b {
                continue;
            }
            let a = (r.offset as usize + a.saturating_sub(usize::from(r.start))).max(from);
            let b = (r.offset as usize + b.saturating_sub(usize::from(r.start))).min(to);
            if a < b {
                range = Some(range.map_or((a - from, b - from), |(x, y)| {
                    (x.min(a - from), y.max(b - from))
                }));
            }
        }
        range
    }

    pub fn output_line(&self, id: u64, from: usize, to: usize) -> Line {
        let Some(output) = self.reading.lines.get(&id) else {
            return Line::default();
        };
        let offset = output
            .spans
            .first()
            .map_or(0, |span| span.reference.offset as usize);
        let text = slice(
            &output.text,
            from.saturating_sub(offset),
            to.saturating_sub(offset),
        );
        let mut styles = BTreeMap::new();
        styles.insert(0, Style::default());
        for span in &output.spans {
            let Some(row) = self.line(span.row) else {
                continue;
            };
            let r = span.reference;
            let default = [Run {
                start: 0,
                style: Style::default(),
            }];
            let runs = if row.runs.is_empty() {
                &default[..]
            } else {
                &row.runs
            };
            for (i, run) in runs.iter().enumerate() {
                let start = usize::from(run.start).max(usize::from(r.start));
                let end = runs
                    .get(i + 1)
                    .map_or(usize::from(r.end), |next| usize::from(next.start))
                    .min(usize::from(r.end));
                let start = r.offset as usize + start.saturating_sub(usize::from(r.start));
                let end = r.offset as usize + end.saturating_sub(usize::from(r.start));
                if start < to && end > from {
                    styles.insert(start.max(from) - from, run.style);
                }
            }
        }
        Line {
            text,
            runs: styles
                .into_iter()
                .filter(|(start, _)| *start <= usize::from(u16::MAX))
                .map(|(start, style)| Run {
                    start: start as u16,
                    style,
                })
                .collect(),
            ..Line::default()
        }
    }

    pub fn reading_line(&self, number: u64) -> Option<Cow<'_, Line>> {
        let line = self.line(number)?;
        let Some(&(start, end)) = self.reading.masked.get(&number) else {
            return Some(Cow::Borrowed(line));
        };
        let mut masked = line.clone();
        masked.text = format!(
            "{}{}{}",
            slice(&line.text, 0, start),
            " ".repeat(end - start),
            slice(&line.text, end, usize::MAX)
        );
        Some(Cow::Owned(masked))
    }

    pub fn reading_min_col(&self, number: u64) -> usize {
        self.reading.masked.get(&number).map_or(0, |(_, end)| *end)
    }
}

fn slice(text: &str, from: usize, to: usize) -> String {
    let mut col = 0;
    let mut result = String::new();
    for (ch, width) in cells(text) {
        if col < from && col + width > from {
            result.extend(std::iter::repeat_n(
                ' ',
                (col + width - from).min(to.saturating_sub(from)),
            ));
        } else if (width > 0 && col >= from && col < to) || (width == 0 && col > from && col <= to)
        {
            result.push(ch);
        }
        col += width;
    }
    result
}
