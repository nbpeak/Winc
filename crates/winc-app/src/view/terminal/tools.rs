use super::*;
use crate::app::terminal::Tool;

pub(super) fn draw_tools(
    app: &App,
    frame: &mut Frame<'_>,
    left: f32,
    y: f32,
    header: Rect,
    hits: &mut Vec<(Rect, HeaderHit)>,
) {
    for (i, tool) in [
        Tool::Find,
        Tool::Clear,
        Tool::Wrap,
        Tool::LineNumbers,
        Tool::Filter,
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(left + i as f32 * (BUTTON + TAB_GAP), y, BUTTON, BUTTON);
        let enabled = app.terminal_tool_enabled(tool);
        let hovered = enabled && app.pointer.hover == Hover::TerminalHeader(HeaderHit::Tool(tool));
        let selected = app.terminal.tab().is_some_and(|tab| match tool {
            Tool::Wrap => tab.reading.wrap,
            Tool::LineNumbers => tab.reading.line_numbers,
            _ => false,
        });
        draw_button(frame, &app.palette, rect, header, hovered, selected);
        let color = if enabled {
            app.palette.text_muted
        } else {
            app.palette.text_dim
        };
        match tool {
            Tool::Find => icons::magnifier(frame, center(rect), color, header),
            Tool::Clear => icons::clear_results(frame, center(rect), color, header),
            Tool::Wrap => icons::return_key(frame, center(rect), color, header),
            Tool::LineNumbers => {
                let width = frame.measure(Font::ui(app.fonts.ui_small), "123");
                ui_text_small(
                    frame,
                    app,
                    rect.x + (rect.w - width) / 2.0,
                    rect,
                    "123",
                    color,
                    header,
                );
            }
            Tool::Filter => icons::filter(frame, center(rect), color, header),
        }
        hits.push((rect.intersect(header), HeaderHit::Tool(tool)));
    }
}
