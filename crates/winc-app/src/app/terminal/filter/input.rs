use winit::event::{KeyEvent, MouseButton};
use winit::keyboard::{Key, NamedKey};

use super::{App, FILTER_ROW, FilterHit, Focus};
use crate::app::{Drag, Hover, Scrollbar};

impl App {
    pub(in crate::app) fn terminal_filters_interactive(&self) -> bool {
        !self.settings.open
            && self.overlays.form_dialog.is_none()
            && self.overlays.alert.is_none()
            && self.popup().is_none()
            && self.bars.extract.draft.is_none()
            && !self.overlays.picker.open
            && !self.search_dialog.open
            && self.bars.goto_input.is_none()
    }

    pub(in crate::app) fn terminal_filter_mouse_down(&mut self, button: MouseButton) -> bool {
        if !self.terminal_filters_interactive() || !self.terminal_filter_shown() {
            return false;
        }
        let (x, y) = self.pointer.mouse;
        let Some(pane) = self.terminal_filters.active_mut() else {
            return false;
        };
        if !pane.rect.contains(x, y) {
            return false;
        }
        if button != MouseButton::Left {
            return true;
        }
        let (track, scroll, content) = pane.scrollbar();
        if x >= track.right() - crate::theme::SCROLLBAR_HIT
            && let Some(thumb) = crate::layout::scrollbar_thumb(track, scroll, content)
        {
            let grab = if (thumb.y..thumb.bottom()).contains(&y) {
                y - thumb.y
            } else {
                thumb.h / 2.0
            };
            self.focus = Focus::TerminalResults;
            self.pointer.drag = Drag::Scrollbar {
                bar: Scrollbar::Terminal,
                grab,
            };
            self.drag_terminal_scrollbar(y, grab);
            return true;
        }
        let hit = pane
            .hits
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit);
        self.focus = Focus::TerminalResults;
        match hit {
            Some(FilterHit::Row(id)) => {
                if let Some(pane) = self.terminal_filters.active_mut() {
                    pane.selected = Some(id);
                }
            }
            None => {}
        }
        self.request_redraw();
        true
    }

    pub(in crate::app) fn terminal_filter_mouse_move(&mut self, x: f32, y: f32) -> bool {
        if self.terminal_filters_interactive()
            && self.terminal_filter_shown()
            && self.pointer.drag == Drag::None
            && self
                .terminal_filters
                .active_mut()
                .is_some_and(|pane| pane.rect.contains(x, y))
        {
            self.update_scrollbar_hover(x, y);
            let on_bar = self
                .terminal_scrollbar()
                .is_some_and(|(track, scroll, content)| {
                    x >= track.right() - crate::theme::SCROLLBAR_HIT
                        && crate::layout::scrollbar_thumb(track, scroll, content).is_some()
                });
            self.pointer.hover = if on_bar {
                Hover::Scrollbar(Scrollbar::Terminal)
            } else {
                Hover::None
            };
            self.update_cursor_icon();
            return true;
        }
        false
    }

    pub(in crate::app) fn terminal_filter_wheel(
        &mut self,
        at: (f32, f32),
        dx: f32,
        dy: f32,
    ) -> bool {
        if !self.terminal_filters_interactive() {
            return false;
        }
        if self.terminal_filters.strip.contains(at.0, at.1) {
            self.terminal_filters.strip_scroll = (self.terminal_filters.strip_scroll
                + if dx.abs() > dy.abs() { dx } else { dy })
            .max(0.0);
            self.request_redraw();
            return true;
        }
        if !self.terminal_filter_shown() {
            return false;
        }
        let Some(pane) = self
            .terminal_filters
            .active_mut()
            .filter(|pane| pane.rect.contains(at.0, at.1))
        else {
            return false;
        };
        if dx.abs() > dy.abs() {
            let longest = pane
                .results
                .values()
                .map(|row| {
                    winc_pty::width::cells(&row.line.text)
                        .map(|(_, width)| width)
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(0);
            let cell = self.metrics.terminal_cell;
            // 正文两侧边距、行号和正文间隙共 72px；只计完整可见单元格，确保宽字符末尾可见。
            let visible = ((pane.rect.w - 72.0).max(0.0) / cell).floor() as usize;
            let maximum = longest.saturating_sub(visible) as f32 * cell;
            pane.horizontal = (pane.horizontal + dx).clamp(0.0, maximum);
        } else {
            pane.sync_scroll();
            pane.set_scroll((pane.scroll as f32 + dy / FILTER_ROW).round().max(0.0) as usize);
        }
        self.request_redraw();
        true
    }

    pub(in crate::app) fn terminal_filter_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) -> bool {
        if self.focus != Focus::TerminalResults || !self.terminal_filter_shown() {
            return false;
        }
        if cmd && base == "w" {
            self.close_terminal_filter();
            return true;
        }
        if cmd && base == "c" {
            self.copy_terminal_filter();
            return true;
        }
        if cmd && base == "a" {
            if let Some(pane) = self.terminal_filters.active_mut() {
                pane.selected = None;
            }
            self.request_redraw();
            return true;
        }
        if matches!(
            event.logical_key,
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp)
        ) {
            if let Some(pane) = self.terminal_filters.active_mut() {
                let ids: Vec<_> = pane.results.keys().copied().collect();
                let selected = pane
                    .selected
                    .and_then(|id| ids.iter().position(|next| *next == id));
                let down = event.logical_key == Key::Named(NamedKey::ArrowDown);
                let index = selected.map_or(0, |index| {
                    if down {
                        (index + 1).min(ids.len().saturating_sub(1))
                    } else {
                        index.saturating_sub(1)
                    }
                });
                pane.selected = ids.get(index).copied();
            }
            self.request_redraw();
            return true;
        }
        !cmd
    }
}
