use super::*;
use crate::app::terminal::{READING_GUTTER, ViewRow};

// Captured horizontal.raw, reduced to the long line and physical-column controls.
const HORIZONTAL: &str = "COLS:012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789 RIGHT_END 界\r\x1b[8G@\x1b[20G|";

fn coordinate_fixture() -> (App, winc_pty::Terminal, u16) {
    let mut app = blank_app(false);
    show_terminal(&mut app, "");
    let tab = app.terminal.tab_mut().unwrap();
    tab.size.cols = 89;
    tab.size.rows = 12;
    let source = tab.id;
    let mut term = winc_pty::Terminal::new(89, 12, 1000);
    term.set_nonce(NONCE.into());
    deliver(
        &mut app,
        &mut term,
        source,
        &format!("\x1b]133;A;signed=1\x07$ sample\r\n\x1b]133;C;nonce={NONCE};cmdline=sample\x07"),
    );
    (app, term, source)
}

fn visible_cursor_col(app: &App) -> usize {
    let tab = app.terminal.tab().unwrap();
    tab.rows_from(0, 1000)
        .into_iter()
        .find_map(|row| match row {
            ViewRow::Output(id, from, to) => tab
                .output_cursor(id, from, to)
                .map(|col| col + READING_GUTTER),
            ViewRow::Line(number) if number == tab.history.1 + u64::from(tab.cursor.row) => {
                Some(usize::from(tab.cursor.col))
            }
            _ => None,
        })
        .expect("the current grid cursor must remain visible")
}

#[test]
fn horizontal_tui_switches_to_native_columns_before_any_input() {
    let (mut app, mut term, source) = coordinate_fixture();
    deliver(&mut app, &mut term, source, HORIZONTAL);
    term.feed(b"\x1b[6n");
    let response = String::from_utf8(term.take_responses()).unwrap();
    assert!(response.ends_with(";21R"));
    let visible = visible_cursor_col(&app);
    assert_eq!(
        visible,
        20,
        "program reports column 21, visible cursor is column {}",
        visible + 1
    );
    let tab = app.terminal.tab().unwrap();
    assert!(tab.reading.interactive);
    assert!(!app.terminal_tool_enabled(Tool::Wrap));
    assert!(
        !tab.rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    assert_eq!(
        tab.rows
            .iter()
            .map(|line| line.text.as_str())
            .filter(|text| text.contains('@'))
            .count(),
        1
    );
    assert_eq!(tab.size.cols, 89);
    draw(&mut app);
}

#[test]
fn horizontal_tui_frame_with_output_credit_pending_cannot_keep_old_projection() {
    let (mut app, mut term, source) = coordinate_fixture();
    let (text, controls) = HORIZONTAL.split_once('\r').unwrap();
    deliver(&mut app, &mut term, source, text);
    assert!(
        app.terminal
            .tab()
            .unwrap()
            .rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    term.feed(format!("\r{controls}").as_bytes());
    // Frame and output metadata have independent helper credits. The grid can arrive first.
    app.terminal_message(FromHelper::Frame {
        tab: source,
        frame: term.take_frame().unwrap(),
    });
    assert_eq!(
        visible_cursor_col(&app),
        20,
        "a fresh frame must invalidate the stale active projection even before OutputCredit returns"
    );
    assert!(
        !app.terminal
            .tab()
            .unwrap()
            .rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    if let Some(batch) = term.take_output() {
        app.terminal_message(FromHelper::Output { tab: source, batch });
    }
    assert_eq!(visible_cursor_col(&app), 20);
}

#[test]
fn cursor_query_alone_publishes_native_rows_even_if_metadata_credit_is_pending() {
    let (mut app, mut term, source) = coordinate_fixture();
    deliver(&mut app, &mut term, source, &"0123456789".repeat(10));
    let original = term.screen_text();
    term.feed(b"\x1b[6n");
    let frame = term
        .take_frame()
        .expect("query fallback must dirty output references");
    app.terminal_message(FromHelper::Frame { tab: source, frame });
    let tab = app.terminal.tab().unwrap();
    assert!(
        !tab.rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    assert_eq!(visible_cursor_col(&app), usize::from(tab.cursor.col));
    assert_eq!(term.screen_text(), original);
    assert!(term.take_output().unwrap().interactive);
}

#[test]
fn horizontal_tui_preserves_prior_numbers_matches_and_resumes_the_next_command() {
    let (mut app, mut term, source) = coordinate_fixture();
    deliver(
        &mut app,
        &mut term,
        source,
        &format!(
            "ERROR retained ordinary\r\n\x1b]133;D;0;nonce={NONCE}\x07\x1b]133;A;signed=1\x07$ "
        ),
    );
    select(&mut app, "ERROR");
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    let retained = *app.terminal_filters.panes[0].results.keys().next().unwrap();
    let ordinary = app.terminal.tab().unwrap().reading.lines[&retained].clone();
    deliver(
        &mut app,
        &mut term,
        source,
        &format!("sample\r\n\x1b]133;C;nonce={NONCE};cmdline=sample\x07{HORIZONTAL}"),
    );
    assert!(app.terminal.tab().unwrap().reading.interactive);
    assert_eq!(
        app.terminal.tab().unwrap().reading.lines[&retained],
        ordinary
    );
    assert_eq!(
        app.terminal_filters.panes[0].results[&retained].line.text,
        "ERROR retained ordinary"
    );
    deliver(
        &mut app,
        &mut term,
        source,
        &format!(
            "\r\n\x1b]133;D;0;nonce={NONCE}\x07\x1b]133;A;signed=1\x07$ next\r\n\x1b]133;C;nonce={NONCE};cmdline=next\x07ERROR next ordinary {}\r\n",
            "0123456789".repeat(12)
        ),
    );
    let tab = app.terminal.tab().unwrap();
    assert!(!tab.reading.interactive);
    let next = tab
        .reading
        .lines
        .values()
        .find(|line| line.title == "next")
        .unwrap();
    assert_eq!(next.number, 1);
    assert_eq!(
        tab.rows_from(0, 1000)
            .iter()
            .filter(|row| matches!(row, ViewRow::Output(id, ..) if *id == next.id))
            .count(),
        2
    );
    assert_eq!(app.terminal_filters.panes[0].results.len(), 2);
    assert!(
        app.terminal_filters.panes[0]
            .results
            .contains_key(&retained)
    );
    assert!(app.terminal_filters.panes[0].results.contains_key(&next.id));
}

#[test]
fn horizontal_tui_fallback_is_local_to_the_source_terminal() {
    let (mut app, mut first, source) = coordinate_fixture();
    deliver(&mut app, &mut first, source, "ordinary first\r\n");
    let mut second = add_tab(&mut app, "independent", "");
    let other = app.terminal.tab().unwrap().id;
    deliver(
        &mut app,
        &mut second,
        other,
        &format!(
            "\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce={NONCE};cmdline=cmd\x07independent output\r\n"
        ),
    );
    let before = app.terminal.tab().unwrap().reading.lines.clone();
    deliver(&mut app, &mut first, source, HORIZONTAL);
    assert_eq!(app.terminal.tab().unwrap().id, other);
    assert!(!app.terminal.tab().unwrap().reading.interactive);
    assert_eq!(app.terminal.tab().unwrap().reading.lines, before);
    assert!(
        app.terminal
            .tab()
            .unwrap()
            .rows_from(0, 1000)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    assert!(
        app.terminal
            .tabs
            .iter()
            .find(|tab| tab.id == source)
            .unwrap()
            .reading
            .interactive
    );
}
