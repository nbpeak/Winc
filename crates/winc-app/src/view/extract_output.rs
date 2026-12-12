use super::*;
use crate::app::Focus;
use crate::app::editor::extract::{OutputHit, Row, choice_label};
use crate::app::workspace::bottom::Page;
use winc_i18n::t;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    if !app.bottom_shown(Page::Extract) {
        return;
    }
    let parts = app.extract_output_parts();
    let palette = app.palette.clone();
    let p = &*palette;
    frame.rect(app.bottom_body(), p.editor_bg);
    let stale = app.extract_output_stale();
    let status = if let Some(job) = app
        .bars
        .extract
        .job
        .as_ref()
        .filter(|job| job.rules.output_panel)
    {
        t!(
            "editor-extract-progress",
            lines = job.progress.load(std::sync::atomic::Ordering::Relaxed)
        )
    } else if stale {
        t!("editor-extract-output-stale").into()
    } else if let Some(completed) = &app.bars.extract.last {
        let mode = if completed.rules.statistics {
            t!("editor-extract-statistics")
        } else {
            match completed.rules.mode {
                winc_config::ExtractMode::LocatedLines => choice_label(1),
                winc_config::ExtractMode::FileName => choice_label(2),
                winc_config::ExtractMode::Lines => choice_label(3),
                winc_config::ExtractMode::Matches => choice_label(4),
            }
        };
        let name = completed.name.chars().take(120).collect::<String>();
        t!(
            "editor-extract-output-ready",
            name = name.as_str(),
            mode = mode,
            matches = completed.result.matches,
            records = completed.result.records
        )
    } else {
        t!("editor-extract-output-waiting").into()
    };
    let status = truncate_end(frame, &status, app.fonts.ui_small, parts.summary.w);
    ui_text_small(
        frame,
        app,
        parts.summary.x,
        parts.summary,
        &status,
        p.text_muted,
        parts.summary,
    );
    for &(rect, choice) in &parts.buttons {
        let enabled = app.extract_output_enabled(choice);
        let hovered = app.pointer.hover == Hover::ExtractOutput(OutputHit::Command(choice));
        if hovered && enabled {
            frame.rect_clipped(rect.inset(2.0, 2.0), 4.0, p.hover, rect);
        }
        let label = if choice == 23
            && app
                .bars
                .extract
                .last
                .as_ref()
                .is_some_and(|completed| completed.rules.statistics)
        {
            t!("editor-extract-output-first")
        } else {
            choice_label(choice)
        };
        ui_text(
            frame,
            app,
            rect.x + 6.0,
            rect,
            label,
            if enabled { p.text } else { p.text_dim },
            rect,
        );
    }
    let Some(mut completed) = app.bars.extract.last.take() else {
        return;
    };
    let view = &mut completed.view;
    let line_height = app.fonts.line_height;
    view.scroll = view.scroll.clamp(
        0.0,
        (view.rows as f64 * f64::from(line_height) - f64::from(parts.body.h)).max(0.0),
    );
    let first = (view.scroll / f64::from(line_height)).floor() as usize;
    let fraction = (view.scroll - first as f64 * f64::from(line_height)) as f32;
    let count = (parts.body.h / line_height).ceil() as usize + 1;
    let font = Font::mono(app.fonts.code);
    let space = frame.measure(font, " ");
    let selection = view.selection();
    view.visible.clear();
    for row in first..view.rows.min(first.saturating_add(count)) {
        let range = view.range(row);
        let text = view.text.slice(range.clone()).to_string();
        let chars: Vec<_> = text.chars().collect();
        let advances = frame.advances(font, &chars);
        let rect = Rect::new(
            parts.body.x,
            parts.body.y + (row - first) as f32 * line_height - fraction,
            parts.body.w,
            line_height,
        );
        let origin = rect.x - view.horizontal;
        let mut stops = vec![(range.start, origin)];
        let mut expanded = String::new();
        let mut width = 0.0;
        for (index, &character) in chars.iter().enumerate() {
            if character == '\t' {
                let spaces = 4 - ((width / space.max(1.0)).round() as usize % 4);
                expanded.extend(std::iter::repeat_n(' ', spaces));
                width += spaces as f32 * space;
            } else {
                expanded.push(character);
                width += advances[index];
            }
            stops.push((range.start + index + 1, origin + width));
        }
        view.width = view.width.max(width + space);
        let start = selection.start.max(range.start).min(range.end);
        let end = selection.end.min(range.end).max(range.start);
        if selection.end > range.start && selection.start <= range.end && !selection.is_empty() {
            let x0 = stops[start - range.start].1;
            let mut x1 = stops[end - range.start].1;
            if selection.end > range.end {
                x1 += space;
            }
            let color = if app.focus == Focus::ExtractOutput {
                p.selection
            } else {
                p.selected_inactive
            };
            frame.rect_clipped(
                Rect::new(x0, rect.y, (x1 - x0).max(0.0), rect.h),
                0.0,
                color,
                parts.body,
            );
        }
        let baseline = baseline_in(rect, app.metrics.mono.ascent, app.metrics.mono.descent);
        frame.text(font, (origin, baseline), &expanded, p.text, parts.body);
        if app.focus == Focus::ExtractOutput
            && selection.is_empty()
            && (range.start..=range.end).contains(&view.head)
        {
            let x = stops[view.head - range.start].1;
            frame.rect_clipped(
                Rect::new(x, rect.y + 2.0, 1.0, (rect.h - 4.0).max(0.0)),
                0.0,
                p.accent,
                parts.body,
            );
        }
        view.visible.push(Row { rect, range, stops });
    }
    app.bars.extract.last = Some(completed);
    for vertical in [true, false] {
        if let Some(thumb) = app.extract_output_thumb(vertical) {
            let track = if vertical {
                parts.vertical
            } else {
                parts.horizontal
            };
            frame.rect_clipped(thumb.inset(2.0, 2.0), 3.0, p.text_dim, track);
        }
    }
}
