use super::*;
use crate::app::terminal::filter::{FILTER_ROW, FilterHit};

pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let active = app.terminal_filters.active;
    let card = app.terminal_filter_rect();
    let mut panes = std::mem::take(&mut app.terminal_filters.panes);
    let p = std::sync::Arc::clone(&app.palette);
    for pane in panes.iter_mut().filter(|pane| Some(pane.id) == active) {
        pane.rect = card;
        frame.rect(card, p.editor_bg);
        pane.hits.clear();
        let body = Rect::new(card.x + 8.0, card.y, card.w - 16.0, card.h);
        let rows = pane.display_rows();
        let shown = (body.h / FILTER_ROW).ceil() as usize;
        pane.sync_scroll();
        if rows.is_empty() {
            let label = if pane.scanning.is_some() {
                t!("terminal-find-searching")
            } else {
                t!("terminal-filter-no-results")
            };
            ui_text_small(
                frame,
                app,
                body.x + 4.0,
                Rect::new(body.x, body.y, body.w, FILTER_ROW),
                label,
                p.text_dim,
                body,
            );
        }
        for (i, &(group, id)) in rows.iter().skip(pane.scroll).take(shown + 1).enumerate() {
            let result = &pane.results[&id];
            let row = Rect::new(body.x, body.y + i as f32 * FILTER_ROW, body.w, FILTER_ROW);
            if group {
                let name = if !result.line.trusted {
                    t!("terminal-filter-unknown").to_owned()
                } else if result.line.title.is_empty() {
                    t!(
                        "terminal-filter-command",
                        number = result.line.command.to_string()
                    )
                } else {
                    result.line.title.clone()
                };
                frame.rect_clipped(row, 0.0, p.selected_inactive, body);
                let name = ellipsize(frame, &name, app.fonts.ui_small, row.w - 12.0);
                ui_text_small(frame, app, row.x + 6.0, row, &name, p.text_muted, body);
                continue;
            }
            if pane.selected == Some(id) {
                frame.rect_clipped(row, 0.0, p.selection, body);
            }
            let label = if result.line.trusted {
                if result
                    .line
                    .spans
                    .first()
                    .is_some_and(|span| span.reference.offset > 0)
                {
                    format!("…{}", result.line.number)
                } else {
                    result.line.number.to_string()
                }
            } else {
                "·".into()
            };
            ui_text_small(frame, app, row.x + 4.0, row, &label, p.text_dim, body);
            let text = Rect::new(row.x + 52.0, row.y, row.w - 56.0, row.h);
            let cell = app.metrics.terminal_cell;
            let from = (pane.horizontal / cell).floor() as usize;
            let until = from + (text.w / cell).ceil() as usize;
            let mut col = 0;
            let visible: String = cells(&result.line.text)
                .filter_map(|(ch, width)| {
                    let include =
                        (col >= from && col < until) || (width == 0 && col > from && col <= until);
                    col += width;
                    include.then_some(ch)
                })
                .collect();
            let line = Line {
                text: visible,
                ..Line::default()
            };
            let colors = Colors {
                p: &p,
                reverse: false,
                min: app.terminal_contrast(),
                bright: false,
            };
            let baseline = baseline_in(
                text,
                app.metrics.terminal.ascent,
                app.metrics.terminal.descent,
            );
            draw_line(
                app,
                frame,
                &colors,
                &line,
                text,
                baseline,
                &[],
                text.intersect(body),
            );
            pane.hits.push((row.intersect(body), FilterHit::Row(id)));
        }
        let (track, scroll, content) = pane.scrollbar();
        let thumb = scrollbar_thumb(track, scroll, content);
        let mut look = app.scrollbar_look(
            ScrollArea::Terminal,
            pane.id | (1 << 63),
            scroll,
            thumb.map(|_| track),
        );
        // Result lists keep an overflow affordance visible, including on first fill.
        look.opacity = 1.0;
        if let Some(thumb) = thumb {
            draw_thumb(frame, &p, thumb, look);
        }
    }
    app.terminal_filters.panes = panes;
}
