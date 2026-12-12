use std::rc::Rc;

use super::reading::Projection;
use super::{Fold, TermTab, ViewRow};

pub(super) struct Layout {
    pub(super) first: u64,
    pub(super) len: u64,
    pub(super) end: u64,
    regions: Vec<Region>,
    projected: Rc<Vec<Projection>>,
}

struct Region {
    start: u64,
    end: u64,
    count: u64,
    kind: Kind,
}

enum Kind {
    Fold(usize),
    Output(usize),
}

impl Layout {
    pub(super) fn new(
        first: u64,
        lines: u64,
        folds: Vec<Fold>,
        projected: Rc<Vec<Projection>>,
    ) -> Self {
        let mut regions: Vec<_> = projected
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.start >= first
                    && p.end <= first + lines
                    && !folds.iter().any(|f| p.start < f.end && p.end > f.start)
            })
            .map(|(i, p)| Region {
                start: p.start,
                end: p.end,
                count: p.slices.len() as u64,
                kind: Kind::Output(i),
            })
            .collect();
        regions.extend(folds.iter().map(|f| Region {
            start: f.start,
            end: f.end,
            count: 1,
            kind: Kind::Fold(f.block),
        }));
        regions.sort_by_key(|r| r.start);
        let len = regions
            .iter()
            .fold(lines as i128, |n, r| {
                n + i128::from(r.count) - i128::from(r.end - r.start)
            })
            .max(0) as u64;
        Self {
            first,
            len,
            end: 0,
            regions,
            projected,
        }
    }

    pub(super) fn top(&self, tab: &TermTab) -> u64 {
        self.end
            .saturating_sub(tab.grid_rows() as u64 + tab.scroll as u64)
    }

    pub(super) fn display_of(&self, line: u64) -> u64 {
        let line = line.max(self.first);
        let mut d = i128::from(line - self.first);
        for region in &self.regions {
            if region.start > line {
                break;
            }
            if line < region.end {
                d -= i128::from(line - region.start);
                if let Kind::Output(i) = region.kind {
                    let projection = &self.projected[i];
                    let col = projection
                        .sources
                        .iter()
                        .find(|(row, _)| *row == line)
                        .map_or(0, |(_, col)| *col);
                    d += projection
                        .slices
                        .partition_point(|(_, end)| *end <= col)
                        .min(projection.slices.len().saturating_sub(1))
                        as i128;
                }
                break;
            }
            d += i128::from(region.count) - i128::from(region.end - region.start);
        }
        d.max(0) as u64
    }

    pub(super) fn output_display(&self, id: u64, col: usize) -> Option<u64> {
        let (mut line, mut display) = (self.first, 0);
        for region in &self.regions {
            display += region.start.saturating_sub(line);
            if let Kind::Output(i) = region.kind {
                let projection = &self.projected[i];
                if projection.id == id {
                    let index = projection
                        .slices
                        .partition_point(|(_, end)| *end <= col)
                        .min(projection.slices.len().saturating_sub(1));
                    return Some(display + index as u64);
                }
            }
            display += region.count;
            line = region.end;
        }
        None
    }

    pub(super) fn row_at(&self, d: u64) -> Option<ViewRow> {
        if d >= self.len {
            return None;
        }
        let (mut line, mut display) = (self.first, 0);
        for region in &self.regions {
            let gap = region.start.saturating_sub(line);
            if d < display + gap {
                return Some(ViewRow::Line(line + d - display));
            }
            display += gap;
            if d < display + region.count {
                return Some(match region.kind {
                    Kind::Fold(block) => ViewRow::Fold(block, region.end - region.start),
                    Kind::Output(i) => {
                        let p = &self.projected[i];
                        let (from, to) = p.slices[(d - display) as usize];
                        ViewRow::Output(p.id, from, to)
                    }
                });
            }
            line = region.end;
            display += region.count;
        }
        Some(ViewRow::Line(line + d - display))
    }
}
