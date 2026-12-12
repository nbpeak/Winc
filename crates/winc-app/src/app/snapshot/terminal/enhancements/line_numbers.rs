use super::*;
use crate::app::terminal::{TermSplit, ViewRow};

fn tool_click(app: &mut App, tool: Tool) {
    draw(app);
    let rect = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tool(tool))
        .unwrap()
        .0;
    click(app, (rect.x + 5.0, rect.y + 5.0));
    draw(app);
}

#[test]
fn line_numbers_toggle_restores_native_grid_and_keeps_reading_preferences() {
    let mut app = blank_app(false);
    let mut term = show_terminal(&mut app, "");
    let source = app.terminal.tab().unwrap().id;
    deliver(
        &mut app,
        &mut term,
        source,
        &format!(
            "\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce={NONCE};cmdline=cmd\x07ERROR {}\r\n",
            "0123456789".repeat(30)
        ),
    );
    tool_click(&mut app, Tool::Wrap);
    let tab = app.terminal.tab_mut().unwrap();
    assert!(tab.reading.line_numbers);
    assert!(!tab.reading.wrap);
    tab.reading.horizontal = 37;
    let size = tab.size;
    let cursor = tab.cursor;
    let lines = tab.reading.lines.clone();
    let native = tab.rows.clone();
    assert!(
        tab.rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    tool_click(&mut app, Tool::LineNumbers);
    let tab = app.terminal.tab().unwrap();
    assert!(!tab.reading.line_numbers);
    assert!(!tab.reading.wrap);
    assert_eq!(tab.reading.horizontal, 37);
    assert_eq!(tab.size, size);
    assert_eq!(tab.cursor, cursor);
    assert_eq!(tab.rows, native);
    assert_eq!(tab.reading.lines, lines);
    assert!(
        !tab.rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    for (index, line) in tab.rows.iter().enumerate() {
        assert_eq!(
            tab.reading_line(tab.history.1 + index as u64).unwrap().text,
            line.text
        );
        assert_eq!(tab.reading_min_col(tab.history.1 + index as u64), 0);
    }
    assert!(!app.terminal_tool_enabled(Tool::Wrap));
    // The first native column must accept a selection without subtracting a gutter.
    let tab = app.terminal.tab().unwrap();
    let row = tab
        .rows
        .iter()
        .position(|line| line.text.starts_with("ERROR"))
        .unwrap();
    let center = cell_center(&app, row, 0);
    let at = (center.0 - 0.4 * app.metrics.terminal_cell, center.1);
    app.pointer.mouse = at;
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_move(at.0 + 2.0 * app.metrics.terminal_cell, at.1);
    app.on_mouse_up(winit::event::MouseButton::Left);
    let tab = app.terminal.tab().unwrap();
    assert_eq!(tab.selection.as_ref().unwrap().anchor.col, 0);
    tool_click(&mut app, Tool::LineNumbers);
    let tab = app.terminal.tab().unwrap();
    assert!(tab.reading.line_numbers);
    assert!(!tab.reading.wrap);
    assert_eq!(tab.reading.horizontal, 37);
    assert_eq!(tab.reading.lines, lines);
    assert!(
        tab.rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    assert!(app.terminal_tool_enabled(Tool::Wrap));
}

#[test]
fn line_numbers_off_keeps_collecting_and_filter_tabs_keep_their_numbers() {
    let mut app = blank_app(false);
    let mut term = show_terminal(&mut app, "");
    let source = app.terminal.tab().unwrap().id;
    deliver(
        &mut app,
        &mut term,
        source,
        &format!(
            "\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce={NONCE};cmdline=cmd\x07ERROR first\r\n"
        ),
    );
    tool_click(&mut app, Tool::LineNumbers);
    select(&mut app, "ERROR");
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    deliver(&mut app, &mut term, source, "ERROR second\r\n");
    draw(&mut app);
    let pane = &app.terminal_filters.panes[0];
    assert_eq!(
        pane.results
            .values()
            .map(|row| row.line.number)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(!app.terminal.tab().unwrap().reading.line_numbers);
    assert_eq!(app.terminal.tab().unwrap().reading.lines.len(), 2);
}

#[test]
fn line_numbers_are_independent_in_split_panes_and_cannot_override_tui() {
    let mut app = blank_app(false);
    let mut first = show_terminal(&mut app, "");
    let source = app.terminal.tab().unwrap().id;
    deliver(
        &mut app,
        &mut first,
        source,
        &format!(
            "\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce={NONCE};cmdline=cmd\x07first output\r\n"
        ),
    );
    let _second = add_tab(&mut app, "second", "");
    let second = app.terminal.tabs.pop().unwrap();
    app.terminal.active = 0;
    app.terminal.tabs[0].split = Some(Box::new(TermSplit {
        others: vec![second],
        at: 0,
    }));
    app.relayout();
    tool_click(&mut app, Tool::LineNumbers);
    assert!(!app.terminal.tab().unwrap().reading.line_numbers);
    app.focus_terminal_pane(1);
    draw(&mut app);
    assert!(app.terminal.tab().unwrap().reading.line_numbers);
    app.focus_terminal_pane(0);
    deliver(&mut app, &mut first, source, "\x1b[8Ginteractive");
    tool_click(&mut app, Tool::LineNumbers);
    let tab = app.terminal.tab().unwrap();
    assert!(tab.reading.line_numbers);
    assert!(tab.reading.interactive);
    assert!(
        !tab.rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    assert!(!app.terminal_tool_enabled(Tool::Wrap));
}
