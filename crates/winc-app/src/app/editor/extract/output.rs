use cpui_render::Rect;
use winc_core::Lines;
use winc_i18n::t;
use winit::event::MouseButton;
use winit::keyboard::{Key, NamedKey};

use crate::app::input::context_menu::MenuTarget;
use crate::app::workspace::bottom::Page;
use crate::app::{App, Drag, Focus};
use crate::keymap::Action;
use crate::layout::{hscrollbar_thumb, scrollbar_thumb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputHit {
    Text,
    Command(u8),
    Vertical,
    Horizontal,
    Background,
}

pub(crate) struct OutputParts {
    pub summary: Rect,
    pub body: Rect,
    pub vertical: Rect,
    pub horizontal: Rect,
    pub buttons: Vec<(Rect, u8)>,
}

impl App {
    pub(crate) fn extract_output_parts(&self) -> OutputParts {
        let area = self.bottom_body();
        let summary = Rect::new(
            area.x + 8.0,
            area.y,
            (area.w - 16.0).max(0.0),
            32.0_f32.min(area.h),
        );
        let busy = self
            .bars
            .extract
            .job
            .as_ref()
            .is_some_and(|job| job.rules.output_panel);
        let choices = if busy {
            &[21, 22, 23, 25][..]
        } else {
            &[21, 22, 23][..]
        };
        let width = ((area.w - 16.0).max(0.0) / choices.len() as f32).min(112.0);
        let buttons = choices
            .iter()
            .enumerate()
            .map(|(index, &choice)| {
                (
                    Rect::new(
                        area.x + 8.0 + index as f32 * width,
                        area.y + 32.0,
                        width,
                        28.0,
                    ),
                    choice,
                )
            })
            .collect();
        let body = Rect::new(
            area.x + 8.0,
            (area.y + 64.0).min(area.bottom()),
            (area.w - 20.0).max(0.0),
            (area.h - 76.0).max(0.0),
        );
        OutputParts {
            summary,
            body,
            vertical: Rect::new(body.right(), body.y, 10.0, body.h),
            horizontal: Rect::new(body.x, body.bottom(), body.w, 10.0),
            buttons,
        }
    }

    pub(crate) fn extract_output_hit(&self, x: f32, y: f32) -> Option<OutputHit> {
        if !self.bottom_shown(Page::Extract) || !self.bottom_body().contains(x, y) {
            return None;
        }
        let parts = self.extract_output_parts();
        Some(
            if let Some((_, choice)) = parts.buttons.iter().find(|(rect, _)| rect.contains(x, y)) {
                OutputHit::Command(*choice)
            } else if parts.vertical.contains(x, y) {
                OutputHit::Vertical
            } else if parts.horizontal.contains(x, y) {
                OutputHit::Horizontal
            } else if parts.body.contains(x, y) {
                OutputHit::Text
            } else {
                OutputHit::Background
            },
        )
    }

    pub(crate) fn extract_output_stale(&self) -> bool {
        self.bars.extract.last.as_ref().is_some_and(|completed| {
            completed.changed
                || self
                    .editor
                    .document(completed.source)
                    .is_none_or(|doc| doc.revision != completed.revision)
        })
    }

    pub(crate) fn extract_output_origin(&self) -> Option<usize> {
        let completed = self.bars.extract.last.as_ref()?;
        let selection = completed.view.selection();
        let at = if selection.is_empty() {
            completed.view.head
        } else {
            selection.start
        };
        let index = completed
            .result
            .origins
            .partition_point(|origin| origin.output <= at)
            .checked_sub(1)?;
        let origin = &completed.result.origins[index];
        (at <= origin.end).then_some(origin.source)
    }

    pub(crate) fn extract_output_enabled(&self, choice: u8) -> bool {
        let completed = self.bars.extract.last.as_ref();
        match choice {
            20 => completed.is_some_and(|completed| !completed.view.selection().is_empty()),
            21 | 22 | 24 => completed.is_some(),
            23 => !self.extract_output_stale() && self.extract_output_origin().is_some(),
            25 => self
                .bars
                .extract
                .job
                .as_ref()
                .is_some_and(|job| job.rules.output_panel),
            _ => true,
        }
    }

    pub(in crate::app) fn close_extract_output(&mut self) {
        if self
            .bars
            .extract
            .job
            .as_ref()
            .is_some_and(|job| job.rules.output_panel)
        {
            self.bars.extract.job = None;
        }
        self.bars.extract.last = None;
        if matches!(
            self.pointer.drag,
            Drag::ExtractText | Drag::ExtractScroll { .. }
        ) {
            self.pointer.drag = Drag::None;
        }
        self.after_bottom_page_closed(Page::Extract);
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn run_extract_output(&mut self, choice: u8) {
        if choice == 23 && self.extract_output_stale() {
            self.flash(t!("editor-extract-output-stale"));
            return;
        }
        if !self.extract_output_enabled(choice) {
            return;
        }
        match choice {
            20 | 21 => {
                if let Some(completed) = &self.bars.extract.last {
                    let text = if choice == 20 {
                        completed.view.selected_text()
                    } else {
                        completed.result.text.clone()
                    };
                    self.set_clipboard(text, false);
                }
            }
            22 => {
                if let Some(completed) = self.bars.extract.last.take() {
                    self.open_extract_document(&completed);
                    self.bars.extract.last = Some(completed);
                }
            }
            23 => {
                if let Some((source, at)) = self
                    .bars
                    .extract
                    .last
                    .as_ref()
                    .zip(self.extract_output_origin())
                    .map(|(completed, at)| (completed.source, at))
                    && let Some(index) = self.editor.index_of(source)
                {
                    let text = self.editor.documents[index].text();
                    let (line, column) = text.pos_to_line_col(at);
                    self.activate_tab(index);
                    self.jump_to(line, column, 0);
                    self.focus = Focus::Editor;
                }
            }
            24 => {
                if let Some(completed) = &mut self.bars.extract.last {
                    completed.view.anchor = 0;
                    completed.view.head = completed.view.text.len_chars();
                }
            }
            25 => self.cancel_extract(),
            _ => (),
        }
        self.request_redraw();
    }

    pub(in crate::app) fn extract_output_action(&mut self, action: Action) -> bool {
        if self.focus != Focus::ExtractOutput {
            return false;
        }
        match action {
            Action::Copy => self.run_extract_output(20),
            Action::SelectAll => self.run_extract_output(24),
            Action::CloseTab => self.close_extract_output(),
            Action::Save | Action::SaveAs | Action::SaveWithoutFormatting => {
                self.run_extract_output(22);
                if self.focus == Focus::Editor {
                    self.run_action(action);
                }
            }
            _ => return false,
        }
        true
    }

    pub(in crate::app) fn extract_output_mouse_down(
        &mut self,
        hit: OutputHit,
        button: MouseButton,
        control_click: bool,
    ) {
        let (x, y) = self.pointer.mouse;
        if button == MouseButton::Right || control_click {
            self.focus = Focus::ExtractOutput;
            self.open_context_menu(MenuTarget::Extract(3), (x, y));
            return;
        }
        if button != MouseButton::Left {
            return;
        }
        match hit {
            OutputHit::Command(choice) => self.run_extract_output(choice),
            OutputHit::Vertical | OutputHit::Horizontal => {
                let vertical = hit == OutputHit::Vertical;
                let parts = self.extract_output_parts();
                let track = if vertical {
                    parts.vertical
                } else {
                    parts.horizontal
                };
                let thumb = self.extract_output_thumb(vertical).unwrap_or(track);
                let coordinate = if vertical { y } else { x };
                let start = if vertical { thumb.y } else { thumb.x };
                let length = if vertical { thumb.h } else { thumb.w };
                let grab = if thumb.contains(x, y) {
                    coordinate - start
                } else {
                    length / 2.0
                };
                self.pointer.drag = Drag::ExtractScroll { vertical, grab };
                self.drag_extract_scroll(vertical, grab, x, y);
            }
            OutputHit::Text => {
                self.focus = Focus::ExtractOutput;
                self.ime.field_preedit.clear();
                let clicks = self.click_count(x, y);
                let extend = self.pointer.modifiers.shift_key();
                if let Some(completed) = &mut self.bars.extract.last
                    && let Some(at) = completed.view.position(x, y)
                {
                    completed.view.select(at, extend);
                    if clicks > 1 {
                        completed.view.select_line();
                    }
                    self.pointer.drag = Drag::ExtractText;
                }
                if self.command_held() {
                    self.pointer.drag = Drag::None;
                    self.run_extract_output(23);
                }
            }
            OutputHit::Background => (),
        }
        self.request_redraw();
    }

    pub(in crate::app) fn drag_extract_text(&mut self, x: f32, y: f32) {
        let parts = self.extract_output_parts();
        let delta = if y < parts.body.y {
            y - parts.body.y
        } else if y > parts.body.bottom() {
            y - parts.body.bottom()
        } else {
            0.0
        };
        if delta != 0.0 {
            let amount = self.drag_scroll_lines(delta.abs() / self.fonts.line_height)
                * self.fonts.line_height;
            self.scroll_extract_output(0.0, amount.copysign(delta));
        } else if x < parts.body.x || x > parts.body.right() {
            let delta = if x < parts.body.x {
                x - parts.body.x
            } else {
                x - parts.body.right()
            };
            let amount =
                self.drag_scroll_lines(delta.abs() / self.metrics.cell) * self.metrics.cell;
            self.scroll_extract_output(amount.copysign(delta), 0.0);
        }
        if let Some(completed) = &mut self.bars.extract.last
            && let Some(at) = completed.view.position(x, y)
        {
            completed.view.select(at, true);
        }
        self.request_redraw();
    }

    pub(in crate::app) fn extract_drag_scrolling(&self) -> bool {
        let Some(completed) = &self.bars.extract.last else {
            return false;
        };
        let view = &completed.view;
        let body = self.extract_output_parts().body;
        let (x, y) = self.pointer.mouse;
        (y < body.y && view.scroll > 0.0)
            || (y > body.bottom()
                && view.scroll
                    < view.rows as f64 * f64::from(self.fonts.line_height) - f64::from(body.h))
            || (x < body.x && view.horizontal > 0.0)
            || (x > body.right() && view.horizontal < view.width - body.w)
    }

    pub(crate) fn extract_output_thumb(&self, vertical: bool) -> Option<Rect> {
        let view = &self.bars.extract.last.as_ref()?.view;
        let parts = self.extract_output_parts();
        if vertical {
            scrollbar_thumb(
                parts.vertical,
                view.scroll as f32,
                view.rows as f32 * self.fonts.line_height,
            )
        } else {
            hscrollbar_thumb(parts.horizontal, view.horizontal, view.width)
        }
    }

    pub(in crate::app) fn drag_extract_scroll(
        &mut self,
        vertical: bool,
        grab: f32,
        x: f32,
        y: f32,
    ) {
        let parts = self.extract_output_parts();
        let thumb = self.extract_output_thumb(vertical);
        if let Some(completed) = &mut self.bars.extract.last {
            let view = &mut completed.view;
            if vertical {
                let fraction = (y - parts.vertical.y - grab)
                    / (parts.vertical.h - thumb.map_or(0.0, |thumb| thumb.h)).max(1.0);
                view.scroll = f64::from(fraction.clamp(0.0, 1.0))
                    * (view.rows as f64 * f64::from(self.fonts.line_height)
                        - f64::from(parts.body.h))
                    .max(0.0);
            } else {
                let fraction = (x - parts.horizontal.x - grab)
                    / (parts.horizontal.w - thumb.map_or(0.0, |thumb| thumb.w)).max(1.0);
                view.horizontal = fraction.clamp(0.0, 1.0) * (view.width - parts.body.w).max(0.0);
            }
        }
        self.request_redraw();
    }

    pub(in crate::app) fn scroll_extract_output(&mut self, dx: f32, dy: f32) {
        let parts = self.extract_output_parts();
        if let Some(completed) = &mut self.bars.extract.last {
            let view = &mut completed.view;
            view.scroll = (view.scroll + f64::from(dy)).clamp(
                0.0,
                (view.rows as f64 * f64::from(self.fonts.line_height) - f64::from(parts.body.h))
                    .max(0.0),
            );
            view.horizontal =
                (view.horizontal + dx).clamp(0.0, (view.width - parts.body.w).max(0.0));
        }
        self.request_redraw();
    }

    pub(in crate::app) fn extract_output_key(&mut self, key: &Key, extend: bool, command: bool) {
        if key == &Key::Named(NamedKey::Enter) {
            self.run_extract_output(23);
            return;
        }
        if matches!(key, Key::Named(NamedKey::Escape | NamedKey::Tab)) {
            self.focus = Focus::Editor;
            return;
        }
        let parts = self.extract_output_parts();
        let Some(completed) = &mut self.bars.extract.last else {
            return;
        };
        let view = &mut completed.view;
        let row = view.row_of(view.head);
        let range = view.range(row);
        let column = view.head.saturating_sub(range.start);
        let step = (parts.body.h / self.fonts.line_height).floor().max(1.0) as usize;
        let next = match key {
            Key::Named(NamedKey::ArrowUp | NamedKey::Home) if command => 0,
            Key::Named(NamedKey::ArrowDown | NamedKey::End) if command => view.text.len_chars(),
            Key::Named(NamedKey::Home) => range.start,
            Key::Named(NamedKey::End) => range.end,
            Key::Named(NamedKey::ArrowLeft) => {
                if command {
                    range.start
                } else {
                    view.head.saturating_sub(1)
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if command {
                    range.end
                } else {
                    (view.head + 1).min(view.text.len_chars())
                }
            }
            Key::Named(
                key @ (NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::PageUp
                | NamedKey::PageDown),
            ) => {
                let target = match key {
                    NamedKey::ArrowUp => row.saturating_sub(1),
                    NamedKey::ArrowDown => row + 1,
                    NamedKey::PageUp => row.saturating_sub(step),
                    _ => row + step,
                };
                let range = view.range(target);
                (range.start + column).min(range.end)
            }
            _ => return,
        };
        view.select(next, extend);
        let y = view.row_of(next) as f64 * f64::from(self.fonts.line_height);
        if y < view.scroll {
            view.scroll = y;
        }
        if y + f64::from(self.fonts.line_height) > view.scroll + f64::from(parts.body.h) {
            view.scroll =
                (y + f64::from(self.fonts.line_height) - f64::from(parts.body.h)).max(0.0);
        }
        let range = view.range(view.row_of(next));
        let x = next.saturating_sub(range.start) as f32 * self.metrics.cell;
        if x < view.horizontal {
            view.horizontal = x;
        }
        if x > view.horizontal + parts.body.w {
            view.horizontal = (x - parts.body.w + self.metrics.cell).max(0.0);
        }
        self.request_redraw();
    }
}
