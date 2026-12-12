mod input;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use cpui_render::Rect;
use winc_pty::output::{OutputBatch, OutputLine};

use super::{App, Focus};

pub(crate) const FILTER_ROW: f32 = 24.0;
const MAX_RESULTS: usize = 10_000;
const MAX_BYTES: usize = 16 << 20;
const TOTAL_BYTES: usize = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilterHit {
    Row(u64),
}

pub(crate) struct ResultLine {
    pub line: OutputLine,
    pub available: bool,
}

pub(crate) struct FilterTab {
    pub id: u64,
    pub source: u16,
    pub generation: u64,
    pub title: String,
    pub keyword: String,
    pub query: String,
    pub rect: Rect,
    pub hits: Vec<(Rect, FilterHit)>,
    pub results: BTreeMap<u64, ResultLine>,
    pub selected: Option<u64>,
    pub scroll: usize,
    pub following: bool,
    pub horizontal: f32,
    pub closed: bool,
    pub limited: bool,
    pub scanning: Option<u64>,
    cutoff: BTreeMap<u64, u64>,
    bytes: usize,
    sequence: u64,
}

#[derive(Default)]
pub(crate) struct Filters {
    pub panes: Vec<FilterTab>,
    pub active: Option<u64>,
    pub strip: Rect,
    pub strip_scroll: f32,
    next: u64,
}

impl Filters {
    pub fn active_mut(&mut self) -> Option<&mut FilterTab> {
        self.panes
            .iter_mut()
            .find(|pane| Some(pane.id) == self.active)
    }

    fn enforce(&mut self) {
        while self.panes.iter().map(|p| p.bytes).sum::<usize>() > TOTAL_BYTES {
            let Some(pane) = self.panes.iter_mut().find(|pane| !pane.results.is_empty()) else {
                break;
            };
            pane.drop_first();
        }
    }
}

impl FilterTab {
    fn new(source: u16, generation: u64, title: String, rect: Rect) -> Self {
        Self {
            id: generation,
            source,
            generation,
            title,
            keyword: String::new(),
            query: String::new(),
            rect,
            hits: Vec::new(),
            results: BTreeMap::new(),
            selected: None,
            scroll: 0,
            following: true,
            horizontal: 0.0,
            closed: false,
            limited: false,
            scanning: None,
            cutoff: BTreeMap::new(),
            bytes: 0,
            sequence: 0,
        }
    }

    pub fn display_rows(&self) -> Vec<(bool, u64)> {
        let mut rows = Vec::new();
        let mut command = None;
        for (&id, row) in &self.results {
            if command != Some(row.line.command) {
                rows.push((true, id));
                command = Some(row.line.command);
            }
            rows.push((false, id));
        }
        rows
    }

    pub fn max_scroll(&self) -> usize {
        let complete = (self.rect.h / FILTER_ROW).floor().max(1.0) as usize;
        self.display_rows().len().saturating_sub(complete)
    }

    pub fn sync_scroll(&mut self) {
        let maximum = self.max_scroll();
        self.scroll = if self.following {
            maximum
        } else {
            self.scroll.min(maximum)
        };
    }

    pub fn set_scroll(&mut self, scroll: usize) {
        let maximum = self.max_scroll();
        self.scroll = scroll.min(maximum);
        self.following = self.scroll == maximum;
    }

    pub fn scrollbar(&self) -> (Rect, f32, f32) {
        let maximum = self.max_scroll() as f32 * FILTER_ROW;
        (
            self.rect,
            self.scroll as f32 * FILTER_ROW,
            self.rect.h + maximum,
        )
    }

    fn remove(&mut self, id: u64) {
        if let Some(old) = self.results.remove(&id) {
            self.bytes -= old.line.text.len() + old.line.title.len();
        }
        if self.selected == Some(id) && !self.results.contains_key(&id) {
            self.selected = None;
        }
    }

    fn drop_first(&mut self) {
        if let Some((&id, _)) = self.results.first_key_value() {
            self.remove(id);
            self.limited = true;
        }
    }

    fn accept(&mut self, line: &OutputLine, available: bool) {
        let offset = line.spans.first().map_or(0, |span| span.reference.offset);
        if let Some(old) = self.results.get_mut(&line.id)
            && old.line.complete
            && offset
                > old
                    .line
                    .spans
                    .first()
                    .map_or(0, |span| span.reference.offset)
        {
            old.available = false;
            return;
        }
        if offset > 0 {
            self.limited = true;
            return;
        }
        let available = available && offset == 0;
        let matches = !self.query.is_empty()
            && !line.truncated
            && self
                .cutoff
                .get(&line.id)
                .is_none_or(|revision| line.revision > *revision)
            && line.text.to_lowercase().contains(&self.query);
        if !matches {
            self.remove(line.id);
            return;
        }
        let selected = self.selected;
        self.remove(line.id);
        self.bytes += line.text.len() + line.title.len();
        self.results.insert(
            line.id,
            ResultLine {
                line: line.clone(),
                available,
            },
        );
        self.selected = selected;
        self.trim(MAX_RESULTS, MAX_BYTES);
    }

    fn trim(&mut self, lines: usize, bytes: usize) {
        while self.results.len() > lines || self.bytes > bytes {
            self.drop_first();
        }
    }

    fn batch(&mut self, batch: &OutputBatch) {
        if batch.sequence <= self.sequence {
            return;
        }
        if batch.gap || self.sequence != 0 && batch.sequence != self.sequence + 1 {
            self.results.clear();
            self.bytes = 0;
            self.selected = None;
            self.scanning = (!self.query.is_empty() && !self.closed).then_some(0);
            self.limited = true;
        }
        self.sequence = batch.sequence;
        for line in &batch.lines {
            if let Some(old) = self.results.get_mut(&line.id)
                && old.line.revision == line.revision
                && old
                    .line
                    .spans
                    .first()
                    .map_or(0, |span| span.reference.offset)
                    < line.spans.first().map_or(0, |span| span.reference.offset)
            {
                old.available = false;
                continue;
            }
            self.accept(
                line,
                line.id >= batch.first && !batch.removed.contains(&line.id),
            );
        }
        for (&id, row) in &mut self.results {
            if id < batch.first || batch.removed.contains(&id) {
                row.available = false;
            }
        }
        for id in &batch.withdrawn {
            self.remove(*id);
        }
        self.limited |= batch.limited;
    }
}

fn source_title(tab: &super::TermTab) -> String {
    let host = tab
        .remote_target
        .as_ref()
        .map(|host| format!(" · {}", host.as_str()));
    format!("{} · #{}{}", tab.label(), tab.id, host.unwrap_or_default())
}

impl App {
    pub(crate) fn terminal_filter_rect(&self) -> Rect {
        let card = self.terminal_whole_card();
        let header = super::header_height(card);
        Rect::new(card.x, card.y + header, card.w, (card.h - header).max(0.0))
    }

    pub(crate) fn terminal_filters_here(&self) -> bool {
        self.terminal.dock_groups(super::Dock::Primary).next() == Some(self.terminal.group_at)
    }

    pub(crate) fn terminal_filter_shown(&self) -> bool {
        self.terminal_filters_here()
            && self.terminal_filters.active.is_some()
            && !self.aux_tab_shown_in_group(self.terminal.group_at)
    }

    pub(crate) fn terminal_filter_keyword(&self) -> Option<String> {
        if self.terminal_filter_shown() {
            return None;
        }
        let tab = self.terminal.tab()?;
        if tab.modes.has(winc_pty::protocol::Modes::ALT_SCREEN) {
            return None;
        }
        let text = tab.selected_text().ok()??;
        (!text.trim().is_empty() && text.len() <= 4096 && !text.contains(['\n', '\r']))
            .then_some(text)
    }

    pub(in crate::app) fn open_terminal_filter(&mut self) {
        let Some(keyword) = self.terminal_filter_keyword() else {
            return;
        };
        let Some(tab) = self.terminal.tab() else {
            return;
        };
        let (source, generation, title) = (tab.id, tab.reading.generation, source_title(tab));
        let filters = &mut self.terminal_filters;
        filters.next = filters.next.saturating_add(1);
        let id = filters.next;
        let mut pane = FilterTab::new(source, generation, title, Rect::default());
        pane.id = id;
        pane.query = keyword.to_lowercase();
        pane.keyword = keyword;
        pane.scanning = Some(0);
        pane.sequence = tab.reading.sequence;
        filters.panes.push(pane);
        filters.active = Some(id);
        filters.strip_scroll = f32::MAX;
        let group = self.ensure_terminal_dock_group(super::Dock::Primary);
        self.focus_terminal_group(group);
        self.focus = Focus::TerminalResults;
        self.terminal_filter_tick();
        self.request_redraw();
    }

    pub(in crate::app) fn terminal_filter_output(&mut self, source: u16, batch: &OutputBatch) {
        let generation = self
            .terminal
            .all_tabs()
            .flat_map(|tab| tab.panes())
            .find(|tab| tab.id == source)
            .map(|tab| tab.reading.generation);
        for pane in &mut self.terminal_filters.panes {
            if pane.source == source && Some(pane.generation) == generation {
                pane.batch(batch);
            }
        }
        self.terminal_filters.enforce();
    }

    pub(in crate::app) fn terminal_filter_tick(&mut self) -> bool {
        let started = Instant::now();
        let mut pending = false;
        for pane in &mut self.terminal_filters.panes {
            let source = self
                .terminal
                .all_tabs()
                .flat_map(|tab| tab.panes())
                .find(|tab| tab.reading.generation == pane.generation);
            let Some(source) = source else {
                pending |= !pane.closed;
                pane.closed = true;
                pane.scanning = None;
                for row in pane.results.values_mut() {
                    row.available = false;
                }
                continue;
            };
            let title = source_title(source);
            pending |= pane.title != title;
            pane.title = title;
            if self.terminal.crashed {
                pending |= !pane.closed;
                pane.closed = true;
            }
            if let Some(start) = pane.scanning {
                pending = true;
                let mut scan = start;
                let mut exhausted = true;
                for (&id, line) in source.reading.lines.range(start..) {
                    pane.accept(line, true);
                    scan = id.saturating_add(1);
                    if started.elapsed() >= Duration::from_millis(3) {
                        exhausted = false;
                        break;
                    }
                }
                pane.scanning = (!exhausted).then_some(scan);
                pending |= pane.scanning.is_some();
            }
        }
        self.terminal_filters.enforce();
        pending
    }

    pub(in crate::app) fn close_terminal_filter(&mut self) {
        let active = self.terminal_filters.active;
        self.terminal_filters
            .panes
            .retain(|pane| Some(pane.id) != active);
        self.terminal_filters.active = None;
        self.focus = if self.terminal.tab().is_some() {
            Focus::Terminal
        } else {
            Focus::Editor
        };
        self.tidy_terminal_groups();
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn copy_terminal_filter(&mut self) {
        let text = self.terminal_filters.active_mut().map(|pane| {
            pane.results
                .iter()
                .filter(|(id, _)| pane.selected.is_none_or(|selected| selected == **id))
                .map(|(_, row)| row.line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
        if let Some(text) = text {
            self.set_clipboard(text, false);
        }
    }
}
