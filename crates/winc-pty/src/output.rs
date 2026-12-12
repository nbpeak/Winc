use std::collections::{BTreeMap, BTreeSet};

mod storage;
#[cfg(test)]
mod tests;

use storage::Storage;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutputRef {
    pub id: u64,
    pub offset: u64,
    pub start: u16,
    pub end: u16,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputSpan {
    pub row: u64,
    pub reference: OutputRef,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputLine {
    pub id: u64,
    pub command: u64,
    pub number: u64,
    pub revision: u64,
    pub title: String,
    pub text: String,
    pub complete: bool,
    pub trusted: bool,
    pub truncated: bool,
    pub spans: Vec<OutputSpan>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputBatch {
    pub first: u64,
    pub sequence: u64,
    pub lines: Vec<OutputLine>,
    pub removed: Vec<u64>,
    pub withdrawn: Vec<u64>,
    pub limited: bool,
    pub interactive: bool,
    pub gap: bool,
    pub tracked: bool,
}

struct Record {
    line: OutputLine,
    cells: Storage,
    dirty: bool,
}

pub(crate) struct Output {
    records: BTreeMap<u64, Record>,
    next: u64,
    command: u64,
    number: u64,
    current: Option<u64>,
    title: String,
    trusted: bool,
    prompt: bool,
    interactive: bool,
    limited: bool,
    changed: bool,
    gap: bool,
    sequence: u64,
    withdrawn: BTreeSet<u64>,
    removed: BTreeSet<u64>,
    max_lines: usize,
    max_cells: usize,
    max_bytes: usize,
    cells: usize,
    bytes: usize,
}

impl Output {
    pub(crate) fn new(lines: usize) -> Self {
        Self {
            records: BTreeMap::new(),
            next: 0,
            command: 0,
            number: 0,
            current: None,
            title: String::new(),
            trusted: false,
            prompt: false,
            interactive: false,
            limited: false,
            changed: false,
            gap: false,
            sequence: 0,
            withdrawn: BTreeSet::new(),
            removed: BTreeSet::new(),
            max_lines: lines.clamp(1, 100_000),
            max_cells: 4 << 20,
            max_bytes: 16 << 20,
            cells: 0,
            bytes: 0,
        }
    }

    pub(crate) fn begin(&mut self, title: String, trusted: bool) {
        self.finish();
        self.command = self.command.wrapping_add(1).max(1);
        self.number = 0;
        self.title = title.chars().take(1024).collect();
        self.trusted = trusted;
        self.prompt = false;
        self.interactive = false;
        self.changed = true;
    }

    pub(crate) fn trust(&mut self) {
        self.trusted = true;
    }

    pub(crate) fn prompt(&mut self) {
        self.finish();
        self.prompt = true;
        self.interactive = false;
        self.changed = true;
    }

    pub(crate) fn untracked_prompt(&mut self) {
        self.finish();
        self.prompt = false;
        self.trusted = false;
        self.title.clear();
        self.interactive = false;
        self.changed = true;
    }

    fn remove(&mut self, id: u64) -> Option<Record> {
        let record = self.records.remove(&id)?;
        self.cells -= record.cells.cells;
        self.bytes -= record.cells.bytes + record.line.title.len();
        Some(record)
    }

    pub(crate) fn finish(&mut self) {
        if let Some(id) = self.current.take() {
            let empty = self
                .records
                .get(&id)
                .is_some_and(|record| !record.line.truncated && record.cells.blank());
            if empty {
                if self.remove(id).is_some() {
                    self.withdrawn.insert(id);
                    self.changed = true;
                }
            } else if let Some(record) = self.records.get_mut(&id) {
                record.line.complete = true;
                record.line.revision = record.line.revision.saturating_add(1);
                record.dirty = true;
            }
        }
        self.prompt = true;
    }

    pub(crate) fn line(&mut self) -> Option<u64> {
        if self.prompt || self.interactive && self.trusted {
            return None;
        }
        if let Some(id) = self.current {
            return Some(id);
        }
        self.next = self.next.wrapping_add(1).max(1);
        self.number = self.number.saturating_add(1);
        let id = self.next;
        self.bytes += self.title.len();
        self.records.insert(
            id,
            Record {
                line: OutputLine {
                    id,
                    command: if self.trusted { self.command } else { 0 },
                    number: self.number,
                    title: self.title.clone(),
                    trusted: self.trusted,
                    revision: 1,
                    ..OutputLine::default()
                },
                cells: Storage::default(),
                dirty: true,
            },
        );
        self.current = Some(id);
        self.enforce_limits();
        Some(id)
    }

    pub(crate) fn newline(&mut self) {
        if self.line().is_none() {
            return;
        }
        if let Some(id) = self.current.take()
            && let Some(record) = self.records.get_mut(&id)
        {
            record.line.complete = true;
            record.line.revision = record.line.revision.saturating_add(1);
            record.dirty = true;
        }
    }

    pub(crate) fn update(&mut self, id: u64, offset: usize, values: Vec<String>) {
        let end = offset.saturating_add(values.len());
        let Some(record) = self.records.get_mut(&id) else {
            return;
        };
        if record.line.complete || record.line.truncated {
            return;
        }
        if end > self.max_cells {
            self.cells -= record.cells.cells;
            self.bytes -= record.cells.bytes;
            record.cells = Storage::default();
            record.line.text = String::new();
            record.line.truncated = true;
            record.line.revision = record.line.revision.saturating_add(1);
            record.dirty = true;
            self.limited = true;
            self.changed = true;
            return;
        }
        let old_cells = record.cells.cells;
        let old_bytes = record.cells.bytes;
        if record.cells.write(offset, values) {
            record.line.revision = record.line.revision.saturating_add(1);
            record.dirty = true;
        }
        self.cells = self.cells - old_cells + record.cells.cells;
        self.bytes = self.bytes - old_bytes + record.cells.bytes;
        self.enforce_limits();
    }

    pub(crate) fn suspend(&mut self, ids: impl Iterator<Item = u64>) -> bool {
        if self.prompt {
            return false;
        }
        for id in ids {
            if self
                .records
                .get(&id)
                .is_some_and(|record| self.trusted && record.line.command != self.command)
            {
                continue;
            }
            if self.remove(id).is_some() {
                self.withdrawn.insert(id);
            }
        }
        self.current = None;
        self.interactive = true;
        self.changed = true;
        self.enforce_limits();
        true
    }

    pub(crate) fn captures(&self, id: u64) -> bool {
        self.records
            .get(&id)
            .is_some_and(|record| !record.line.complete && !record.line.truncated)
    }

    pub(crate) fn contains(&self, id: u64) -> bool {
        self.records.contains_key(&id)
    }

    pub(crate) fn clear(&mut self, kept: &BTreeSet<u64>) {
        let removed: Vec<_> = self
            .records
            .keys()
            .filter(|id| !kept.contains(id))
            .copied()
            .collect();
        for id in removed {
            self.remove(id);
            self.removed.insert(id);
        }
        self.current = self.current.filter(|id| kept.contains(id));
        self.changed = true;
        self.enforce_limits();
    }

    fn enforce_limits(&mut self) {
        while self.records.len() > self.max_lines
            || self.cells > self.max_cells
            || self.bytes > self.max_bytes
        {
            let Some((&id, _)) = self.records.first_key_value() else {
                break;
            };
            self.remove(id);
            self.removed.insert(id);
            self.limited = true;
            self.changed = true;
        }
        let first = self
            .records
            .first_key_value()
            .map_or(self.next.saturating_add(1), |(id, _)| *id);
        self.removed.retain(|id| *id >= first);
        while self.withdrawn.len() > self.max_lines * 2 {
            self.withdrawn.pop_first();
            self.limited = true;
            self.gap = true;
        }
    }

    pub(crate) fn take(
        &mut self,
        positions: &BTreeMap<u64, Vec<OutputSpan>>,
    ) -> Option<OutputBatch> {
        for (&id, record) in &mut self.records {
            let spans = if record.line.truncated {
                &[][..]
            } else {
                positions.get(&id).map(Vec::as_slice).unwrap_or_default()
            };
            if record.line.spans != spans {
                record.line.spans = spans.to_vec();
                record.dirty = true;
            }
        }
        let dead: Vec<_> = self
            .records
            .keys()
            .copied()
            .filter(|id| !positions.contains_key(id) && Some(*id) != self.current)
            .collect();
        let mut lines = Vec::new();
        for record in self.records.values_mut() {
            if record.dirty {
                let offset = record
                    .line
                    .spans
                    .first()
                    .map_or(0, |span| span.reference.offset as usize);
                record.line.text = record.cells.text(offset);
                lines.push(record.line.clone());
                record.dirty = false;
            }
        }
        for id in dead {
            if self.remove(id).is_some() {
                self.removed.insert(id);
            }
        }
        if lines.is_empty() && self.removed.is_empty() && self.withdrawn.is_empty() && !self.changed
        {
            return None;
        }
        self.changed = false;
        self.sequence = self.sequence.wrapping_add(1);
        Some(OutputBatch {
            first: self
                .records
                .first_key_value()
                .map_or(self.next.saturating_add(1), |(id, _)| *id),
            sequence: self.sequence,
            lines,
            removed: std::mem::take(&mut self.removed).into_iter().collect(),
            withdrawn: std::mem::take(&mut self.withdrawn).into_iter().collect(),
            limited: self.limited,
            interactive: self.interactive,
            gap: std::mem::take(&mut self.gap),
            tracked: self.trusted,
        })
    }
}
