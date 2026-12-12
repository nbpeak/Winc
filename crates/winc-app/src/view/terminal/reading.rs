use super::*;
use crate::app::terminal::{Point, READING_GUTTER};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_output(
    app: &App,
    frame: &mut Frame<'_>,
    tab: &TermTab,
    colors: &Colors<'_>,
    id: u64,
    from: usize,
    to: usize,
    row: Rect,
    clip: Rect,
    focused: bool,
) {
    let Some(output) = tab.reading.lines.get(&id) else {
        return;
    };
    let cell = app.metrics.terminal_cell;
    let gutter = READING_GUTTER as f32 * cell;
    let first = output
        .spans
        .first()
        .map_or(0, |span| span.reference.offset as usize);
    if from == first {
        let label = if output
            .spans
            .first()
            .is_some_and(|span| span.reference.offset > 0)
        {
            format!("…{}", output.number)
        } else {
            output.number.to_string()
        };
        let number = Rect::new(row.x, row.y, gutter - cell, row.h);
        let width = frame.measure(Font::ui(app.fonts.ui_small), &label);
        ui_text_small(
            frame,
            app,
            (number.right() - width).max(number.x),
            number,
            &label,
            app.palette.text_dim,
            number.intersect(clip),
        );
    }
    let offset = if tab.reading.wrap {
        0
    } else {
        tab.reading.horizontal
    };
    let start = from.saturating_add(offset).min(to);
    let end = to.min(start + (row.w / cell).ceil() as usize);
    let line = tab.output_line(id, start, end);
    let body = Rect::new(row.x + gutter, row.y, (row.w - gutter).max(0.0), row.h);
    let mut marks = Vec::new();
    if let Some((a, b)) = tab.selection_range()
        && let Some((a, b)) = tab.output_range(id, start, end, a, b)
    {
        marks.push((
            a,
            b,
            if focused {
                app.palette.selection
            } else {
                app.palette.selected_inactive
            },
        ));
    }
    if let Some(find) = app.terminal.find.as_ref().filter(|find| find.tab == tab.id) {
        for (i, &(a, b)) in find.matches.iter().enumerate() {
            if let Some((a, b)) = tab.output_range(id, start, end, a, b) {
                marks.push((
                    a,
                    b,
                    if find.current == Some(i) {
                        app.palette.search_current
                    } else {
                        app.palette.search_match
                    },
                ));
            }
        }
    }
    let baseline = baseline_in(
        body,
        app.metrics.terminal.ascent,
        app.metrics.terminal.descent,
    );
    draw_line(
        app,
        frame,
        colors,
        &line,
        body,
        baseline,
        &marks,
        body.intersect(clip),
    );
    if let Some(link) = app.terminal.link.as_ref().filter(|link| link.tab == tab.id)
        && let Some((a, b)) = tab.output_range(
            id,
            start,
            end,
            Point {
                line: link.line,
                col: link.start,
            },
            Point {
                line: link.line,
                col: link.end,
            },
        )
    {
        frame.rect_clipped(
            Rect::new(
                body.x + a as f32 * cell,
                baseline + 2.0,
                (b - a) as f32 * cell,
                1.0,
            ),
            0.0,
            app.palette.accent,
            body.intersect(clip),
        );
    }
}
