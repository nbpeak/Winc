use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Output,
    Mode,
    Before,
    After,
    Separator,
    Statistics,
    Limit,
    Csv,
    Ignored,
    IgnoreInput,
    Add,
    Delete,
    Reset,
    Cancel,
    Confirm,
    Close,
}

pub(crate) struct Draft {
    pub rules: ExtractRules,
    pub fields: [TextField; 5],
    pub focus: Part,
    pub selected: Option<usize>,
    pub list_scroll: usize,
    pub error: Option<String>,
    pub scroll: f32,
}

impl Draft {
    pub fn new(rules: ExtractRules) -> Self {
        let values = [
            rules.before.to_string(),
            rules.after.to_string(),
            rules.separator.clone(),
            rules.limit.to_string(),
            String::new(),
        ];
        Self {
            rules,
            fields: values.map(|text| {
                let mut field = TextField::default();
                field.set_text(&text);
                field
            }),
            focus: Part::Output,
            selected: None,
            list_scroll: 0,
            error: None,
            scroll: 0.0,
        }
    }

    pub fn reveal_selected(&mut self) {
        if let Some(selected) = self.selected {
            if selected < self.list_scroll {
                self.list_scroll = selected;
            }
            if selected >= self.list_scroll + 3 {
                self.list_scroll = selected.saturating_sub(2);
            }
        }
        self.list_scroll = self
            .list_scroll
            .min(self.rules.ignored.len().saturating_sub(3));
    }

    pub fn field_index(part: Part) -> Option<usize> {
        match part {
            Part::Before => Some(0),
            Part::After => Some(1),
            Part::Separator => Some(2),
            Part::Limit => Some(3),
            Part::IgnoreInput => Some(4),
            _ => None,
        }
    }

    pub fn field(&mut self) -> Option<&mut TextField> {
        Some(&mut self.fields[Self::field_index(self.focus)?])
    }

    pub fn enabled(&self, part: Part) -> bool {
        match part {
            Part::Mode => !self.rules.statistics,
            Part::Before | Part::After => self.rules.uses_context(),
            Part::Separator => {
                self.rules.uses_context()
                    && [0, 1].into_iter().any(|index| {
                        self.fields[index]
                            .text()
                            .parse::<usize>()
                            .is_ok_and(|value| value > 0)
                    })
            }
            Part::Limit | Part::Csv | Part::Ignored | Part::IgnoreInput | Part::Add => {
                self.rules.statistics
            }
            Part::Delete => self.rules.statistics && self.selected.is_some(),
            _ => true,
        }
    }

    pub fn validated(&self) -> Result<ExtractRules, String> {
        let mut rules = self.rules.clone();
        let number = |index: usize, min: usize, max: usize| -> Result<usize, String> {
            let text = self.fields[index].text();
            text.parse::<usize>()
                .ok()
                .filter(|value| {
                    text.bytes().all(|byte| byte.is_ascii_digit()) && (min..=max).contains(value)
                })
                .ok_or_else(|| t!("editor-extract-number-invalid", min = min, max = max))
        };
        for (index, minimum, maximum, active) in [
            (0, 0, 1000, rules.uses_context()),
            (1, 0, 1000, rules.uses_context()),
            (3, 1, 10000, rules.statistics),
        ] {
            match number(index, minimum, maximum) {
                Ok(value) => match index {
                    0 => rules.before = value,
                    1 => rules.after = value,
                    _ => rules.limit = value,
                },
                Err(error) if active => return Err(error),
                Err(_) => (),
            }
        }
        rules.separator = self.fields[2].text().into();
        Ok(rules)
    }

    pub fn parts(&self) -> Vec<Part> {
        [
            Part::Output,
            Part::Mode,
            Part::Before,
            Part::After,
            Part::Separator,
            Part::Statistics,
            Part::Limit,
            Part::Csv,
            Part::Ignored,
            Part::IgnoreInput,
            Part::Add,
            Part::Delete,
            Part::Reset,
            Part::Cancel,
            Part::Confirm,
            Part::Close,
        ]
        .into_iter()
        .filter(|part| self.enabled(*part))
        .collect()
    }
}

pub(crate) struct Geometry {
    pub card: Rect,
    pub body: Rect,
    pub controls: Vec<(Part, Rect)>,
    pub list: Rect,
}

impl Geometry {
    pub fn new(window: Rect, scroll: f32) -> Self {
        let width = 580.0_f32.min((window.w - 24.0).max(0.0));
        let top = window.y + crate::theme::TOP_BAR_END;
        let height = 600.0_f32.min((window.bottom() - top - 24.0).max(0.0));
        let card = Rect::new(
            window.x + (window.w - width) / 2.0,
            (window.y + (window.h - height) / 2.0).max(top + 12.0),
            width,
            height,
        );
        let body = Rect::new(
            card.x + 16.0,
            card.y + 48.0,
            (width - 32.0).max(0.0),
            (height - 132.0).max(0.0),
        );
        let label = (body.w * 0.44).min(210.0);
        let control_x = body.x + label;
        let control_w = (body.w - label).max(0.0);
        let mut controls = Vec::new();
        let mut row = |part, index: usize, full| {
            controls.push((
                part,
                Rect::new(
                    if full { body.x } else { control_x },
                    body.y + index as f32 * 36.0 - scroll,
                    if full { body.w } else { control_w },
                    28.0,
                ),
            ));
        };
        row(Part::Output, 0, true);
        row(Part::Mode, 1, false);
        row(Part::Before, 2, false);
        row(Part::After, 3, false);
        row(Part::Separator, 4, false);
        row(Part::Statistics, 5, true);
        row(Part::Limit, 6, false);
        row(Part::Csv, 7, false);
        let list = Rect::new(control_x, body.y + 8.0 * 36.0 - scroll, control_w, 84.0);
        controls.push((Part::Ignored, list));
        controls.push((
            Part::IgnoreInput,
            Rect::new(body.x, list.bottom() + 8.0, (body.w - 128.0).max(0.0), 28.0),
        ));
        controls.push((
            Part::Add,
            Rect::new(body.right() - 120.0, list.bottom() + 8.0, 56.0, 28.0),
        ));
        controls.push((
            Part::Delete,
            Rect::new(body.right() - 60.0, list.bottom() + 8.0, 60.0, 28.0),
        ));
        let footer = card.bottom() - 44.0;
        controls.extend([
            (Part::Reset, Rect::new(body.x, footer, 64.0, 28.0)),
            (
                Part::Cancel,
                Rect::new(body.right() - 140.0, footer, 64.0, 28.0),
            ),
            (
                Part::Confirm,
                Rect::new(body.right() - 68.0, footer, 68.0, 28.0),
            ),
            (
                Part::Close,
                Rect::new(card.right() - 36.0, card.y + 10.0, 24.0, 24.0),
            ),
        ]);
        Self {
            card,
            body,
            controls,
            list,
        }
    }

    pub fn rect(&self, part: Part) -> Rect {
        self.controls
            .iter()
            .find(|(p, _)| *p == part)
            .map_or(Rect::default(), |(_, rect)| *rect)
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Part> {
        self.controls
            .iter()
            .find(|(part, rect)| {
                rect.contains(x, y)
                    && (matches!(
                        part,
                        Part::Reset | Part::Cancel | Part::Confirm | Part::Close
                    ) || self.body.contains(x, y))
            })
            .map(|(part, _)| *part)
    }
}

impl App {
    pub(crate) fn extract_geometry(&self) -> Geometry {
        Geometry::new(
            self.layout.window,
            self.bars
                .extract
                .draft
                .as_ref()
                .map_or(0.0, |draft| draft.scroll),
        )
    }

    pub(in crate::app) fn close_extract_options(&mut self) {
        self.bars.extract.draft = None;
        self.focus = Focus::Search;
        self.ime.field_preedit.clear();
        self.request_redraw();
    }

    pub(in crate::app) fn confirm_extract_options(&mut self) {
        let Some(draft) = &mut self.bars.extract.draft else {
            return;
        };
        let rules = match draft.validated() {
            Ok(rules) => rules,
            Err(error) => {
                draft.error = Some(error);
                self.request_redraw();
                return;
            }
        };
        self.vim_swap_options();
        let mut config = self.config.clone();
        self.vim_swap_options();
        config.extract = Some(rules.clone());
        if let Some(path) = &self.store.config_path {
            match config.save_to(path, &self.store.saved_config) {
                Ok(saved) => {
                    self.store.saved_config = saved.config.clone();
                    self.vim_swap_options();
                    self.adopt_config(saved.config);
                    self.vim_swap_options();
                    if let Some(backup) = saved.backup {
                        self.notify(
                            NoticeKind::Warning,
                            t!(
                                "settings-config-backed-up",
                                path = backup.path.display().to_string()
                            ),
                        );
                    }
                }
                Err(error) => {
                    if let Some(draft) = &mut self.bars.extract.draft {
                        draft.error = Some(t!(
                            "settings-config-write-failed",
                            error = error.to_string()
                        ));
                    }
                    self.request_redraw();
                    return;
                }
            }
        }
        self.config.extract = Some(rules);
        self.store.config_rev += 1;
        self.close_extract_options();
    }

    pub(in crate::app) fn activate_extract_part(&mut self, part: Part) {
        let geometry = self.extract_geometry();
        let Some(draft) = &mut self.bars.extract.draft else {
            return;
        };
        if !draft.enabled(part) {
            return;
        }
        draft.focus = part;
        draft.error = None;
        match part {
            Part::Output => draft.rules.output_panel = !draft.rules.output_panel,
            Part::Statistics => draft.rules.statistics = !draft.rules.statistics,
            Part::Mode => self.extract_menu(1, geometry.rect(part)),
            Part::Csv => self.extract_menu(2, geometry.rect(part)),
            Part::Reset => *draft = Draft::new(ExtractRules::default()),
            Part::Cancel | Part::Close => self.close_extract_options(),
            Part::Confirm => self.confirm_extract_options(),
            Part::Add => {
                let text = draft.fields[4].text();
                if !text.is_empty() {
                    let key = |text: &str| {
                        if self.bars.search.case_sensitive {
                            text.to_owned()
                        } else {
                            extract::fold_key(text)
                        }
                    };
                    if draft
                        .rules
                        .ignored
                        .iter()
                        .any(|item| key(item) == key(text))
                    {
                        draft.error = Some(t!("editor-extract-ignore-duplicate").into());
                    } else {
                        draft.rules.ignored.push(text.into());
                        draft.selected = Some(draft.rules.ignored.len() - 1);
                        draft.reveal_selected();
                        draft.fields[4].set_text("");
                    }
                }
            }
            Part::Delete => {
                if let Some(index) = draft
                    .selected
                    .filter(|index| *index < draft.rules.ignored.len())
                {
                    draft.rules.ignored.remove(index);
                    draft.selected = index.checked_sub(1);
                    draft.reveal_selected();
                }
            }
            _ => (),
        }
        self.request_redraw();
    }

    pub(in crate::app) fn click_extract_options(&mut self, x: f32, y: f32) {
        let geometry = self.extract_geometry();
        let Some(part) = geometry.hit(x, y) else {
            return;
        };
        if let Some(draft) = &mut self.bars.extract.draft {
            if !draft.enabled(part) {
                return;
            }
            if part == Part::Ignored {
                let first = draft.list_scroll;
                let index = first + ((y - geometry.list.y) / 28.0) as usize;
                draft.selected = (index < draft.rules.ignored.len()).then_some(index);
            }
        }
        self.activate_extract_part(part);
        if Draft::field_index(part).is_some() {
            self.click_field(x, y);
        }
    }

    pub(in crate::app) fn extract_options_action(&mut self, action: crate::keymap::Action) {
        use crate::keymap::Action;
        self.focus = Focus::Dialog;
        if action == Action::CloseTab {
            self.close_extract_options();
            return;
        }
        if !self.bars.extract.draft.as_ref().is_some_and(|draft| {
            Draft::field_index(draft.focus).is_some() && draft.enabled(draft.focus)
        }) {
            return;
        }
        match action {
            Action::SelectAll => self.edit_field(|field| {
                field.select_all();
                false
            }),
            Action::Copy => self.copy_field(false),
            Action::Cut => self.copy_field(true),
            Action::Paste => self.paste(),
            Action::Undo => self.edit_field(crate::field::TextField::undo),
            Action::Redo => self.edit_field(crate::field::TextField::redo),
            _ => (),
        }
    }

    pub(in crate::app) fn extract_options_key(&mut self, event: &KeyEvent, base: &str, cmd: bool) {
        let Some(draft) = &mut self.bars.extract.draft else {
            return;
        };
        let part = draft.focus;
        match event.logical_key {
            Key::Named(NamedKey::Escape) => self.close_extract_options(),
            Key::Named(NamedKey::Tab) => {
                let parts = draft.parts();
                let index = parts.iter().position(|p| *p == part).unwrap_or(0);
                draft.focus = parts[if self.pointer.modifiers.shift_key() {
                    (index + parts.len() - 1) % parts.len()
                } else {
                    (index + 1) % parts.len()
                }];
                let part = draft.focus;
                let rect = self.extract_geometry().rect(part);
                let body = self.extract_geometry().body;
                if !matches!(
                    part,
                    Part::Reset | Part::Cancel | Part::Confirm | Part::Close
                ) {
                    let delta = if rect.y < body.y {
                        body.y - rect.y
                    } else if rect.bottom() > body.bottom() {
                        body.bottom() - rect.bottom()
                    } else {
                        0.0
                    };
                    self.scroll_extract_options(delta);
                }
            }
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) if part == Part::Ignored => {
                let count = draft.rules.ignored.len();
                if count > 0 {
                    draft.selected = Some(match draft.selected {
                        None => 0,
                        Some(index) if event.logical_key == Key::Named(NamedKey::ArrowDown) => {
                            (index + 1).min(count - 1)
                        }
                        Some(index) => index.saturating_sub(1),
                    });
                    draft.reveal_selected();
                }
            }
            Key::Named(NamedKey::Enter) if part == Part::IgnoreInput => {
                self.activate_extract_part(Part::Add)
            }
            Key::Named(NamedKey::Enter) if Draft::field_index(part).is_some() => {
                self.confirm_extract_options()
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) if Draft::field_index(part).is_none() => {
                self.activate_extract_part(part)
            }
            _ if cmd && base == "v" => self.paste(),
            _ if Draft::field_index(part).is_some() => self.on_key_field(event, base, cmd),
            _ => (),
        }
        self.request_redraw();
    }

    pub(in crate::app) fn scroll_extract_options_at(&mut self, x: f32, y: f32, delta: f32) {
        let geometry = self.extract_geometry();
        if geometry.body.contains(x, y)
            && geometry.list.contains(x, y)
            && let Some(draft) = &mut self.bars.extract.draft
            && draft.rules.statistics
        {
            let rows = (delta.abs() / 28.0).ceil() as usize;
            draft.list_scroll = if delta > 0.0 {
                draft.list_scroll.saturating_sub(rows)
            } else {
                draft
                    .list_scroll
                    .saturating_add(rows)
                    .min(draft.rules.ignored.len().saturating_sub(3))
            };
            self.request_redraw();
        } else {
            self.scroll_extract_options(delta);
        }
    }

    pub(in crate::app) fn scroll_extract_options(&mut self, delta: f32) {
        let body = self.extract_geometry().body;
        if let Some(draft) = &mut self.bars.extract.draft {
            draft.scroll = (draft.scroll - delta).clamp(0.0, (416.0 - body.h).max(0.0));
        }
        self.request_redraw();
    }
}
