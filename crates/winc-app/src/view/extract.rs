use super::*;
use crate::app::editor::extract::{Draft, Part, choice_label};
use crate::layout::SearchButton;
use winc_config::{ExtractCsv, ExtractMode};
use winc_i18n::t;

pub(super) fn draw_action(app: &App, frame: &mut Frame<'_>, parts: &SearchParts) {
    let p = &*app.palette;
    let busy = app.bars.extract.job.is_some();
    let enabled = busy || (app.can_extract() && !app.bars.search.query.is_empty());
    for (rect, arrow) in [(parts.extract, false), (parts.extract_arrow, true)] {
        let focused =
            app.focus == crate::app::Focus::Search && app.bars.extract.button_focus == Some(arrow);
        let button = if arrow {
            SearchButton::ExtractArrow
        } else {
            SearchButton::Extract
        };
        let usable = arrow || enabled;
        let hovered = usable && app.pointer.hover == Hover::Search(button);
        let pressed = arrow && app.extract_menu_open();
        if focused {
            field_box(app, frame, rect, p.popup_bg, true, false);
        }
        draw_button(frame, p, rect, app.layout.search, hovered, pressed);
        if arrow {
            icons::chevron(
                frame,
                center(rect),
                8.0,
                icons::Direction::Down,
                p.text_muted,
                rect,
            );
            continue;
        }
        let text = if busy {
            t!("editor-extract-cancel")
        } else {
            t!("editor-extract")
        };
        let width = frame.measure(Font::ui(app.fonts.ui), text);
        ui_text(
            frame,
            app,
            rect.x + (rect.w - width) / 2.0,
            rect,
            text,
            if usable { p.text_muted } else { p.text_dim },
            rect,
        );
    }
    let rect = parts.status;
    let status = if let Some(job) = &app.bars.extract.job {
        t!(
            "editor-extract-progress",
            lines = job.progress.load(std::sync::atomic::Ordering::Relaxed)
        )
    } else if !app.can_extract() {
        t!("editor-extract-source-only").into()
    } else {
        String::new()
    };
    ui_text_small(frame, app, rect.x, rect, &status, p.text_dim, rect);
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let geometry = app.extract_geometry();
    let Some(mut draft) = app.bars.extract.draft.take() else {
        return;
    };
    let palette = app.palette.clone();
    let p = &*palette;
    frame.rect(app.layout.window, p.scrim);
    draw_card(frame, p, geometry.card, RADIUS_CARD, p.editor_bg);
    let title = Rect::new(
        geometry.card.x + 16.0,
        geometry.card.y,
        geometry.card.w - 60.0,
        44.0,
    );
    ui_text(
        frame,
        app,
        title.x,
        title,
        t!("editor-extract-options"),
        p.text,
        title,
    );
    let mut caret = None;
    frame.within(geometry.body, |frame| {
        for &(part, rect) in &geometry.controls {
            if matches!(
                part,
                Part::Reset | Part::Cancel | Part::Confirm | Part::Close
            ) {
                continue;
            }
            let enabled = draft.enabled(part);
            let focused = draft.focus == part;
            let color = if enabled { p.text } else { p.text_dim };
            let label = match part {
                Part::Before => t!("editor-extract-before"),
                Part::After => t!("editor-extract-after"),
                Part::Separator => t!("editor-extract-separator"),
                Part::Mode => t!("editor-extract-mode"),
                Part::Limit => t!("editor-extract-limit"),
                Part::Csv => t!("editor-extract-csv"),
                Part::Ignored => t!("editor-extract-ignored"),
                _ => "",
            };
            if !label.is_empty() {
                let label_rect = Rect::new(
                    geometry.body.x,
                    rect.y,
                    (rect.x - geometry.body.x - 8.0).max(0.0),
                    28.0,
                );
                ui_text(
                    frame,
                    app,
                    label_rect.x,
                    label_rect,
                    label,
                    color,
                    label_rect,
                );
            }
            if let Some(index) = Draft::field_index(part) {
                field_box(app, frame, rect, p.editor_bg, enabled && focused, false);
                let input = rect.inset(6.0, 0.0);
                let found = draw_bar_field(
                    app,
                    frame,
                    input,
                    &mut draft.fields[index],
                    "",
                    enabled && focused,
                );
                if enabled && focused {
                    caret = found;
                }
                continue;
            }
            field_box(app, frame, rect, p.editor_bg, enabled && focused, false);
            let text = match part {
                Part::Output => format!(
                    "{}  {}",
                    if draft.rules.output_panel {
                        "☑"
                    } else {
                        "☐"
                    },
                    t!("editor-extract-output")
                ),
                Part::Statistics => format!(
                    "{}  {}",
                    if draft.rules.statistics { "☑" } else { "☐" },
                    t!("editor-extract-statistics")
                ),
                Part::Mode => format!(
                    "{}  ▾",
                    choice_label(match draft.rules.mode {
                        ExtractMode::LocatedLines => 1,
                        ExtractMode::FileName => 2,
                        ExtractMode::Lines => 3,
                        ExtractMode::Matches => 4,
                    })
                ),
                Part::Csv => format!(
                    "{}  ▾",
                    choice_label(match draft.rules.csv {
                        ExtractCsv::Comma => 5,
                        ExtractCsv::Tab => 6,
                        ExtractCsv::Semicolon => 7,
                    })
                ),
                Part::Add => t!("editor-extract-add").into(),
                Part::Delete => t!("editor-extract-delete").into(),
                Part::Ignored => {
                    let first = draft.list_scroll;
                    for (row, value) in draft.rules.ignored.iter().enumerate().skip(first).take(3) {
                        let item =
                            Rect::new(rect.x, rect.y + (row - first) as f32 * 28.0, rect.w, 28.0);
                        if draft.selected == Some(row) {
                            frame.rect(item, p.hover);
                        }
                        ui_text(frame, app, item.x + 6.0, item, value, color, item);
                    }
                    String::new()
                }
                _ => String::new(),
            };
            ui_text(frame, app, rect.x + 6.0, rect, &text, color, rect);
        }
    });
    for part in [Part::Reset, Part::Cancel, Part::Confirm, Part::Close] {
        let rect = geometry.rect(part);
        field_box(app, frame, rect, p.editor_bg, draft.focus == part, false);
        let text = match part {
            Part::Reset => t!("editor-extract-reset"),
            Part::Cancel => t!("editor-extract-cancel"),
            Part::Confirm => t!("editor-extract-confirm"),
            _ => "×",
        };
        ui_text(frame, app, rect.x + 8.0, rect, text, p.text, rect);
    }
    if let Some(error) = &draft.error {
        let rect = Rect::new(
            geometry.body.x,
            geometry.card.bottom() - 78.0,
            geometry.body.w,
            28.0,
        );
        ui_text_small(frame, app, rect.x, rect, error, p.error, rect);
    }
    app.ime.cursor = caret;
    app.bars.extract.draft = Some(draft);
}
