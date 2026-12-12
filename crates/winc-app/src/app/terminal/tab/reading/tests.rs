use super::*;
use winc_pty::{Terminal, protocol::Size};

fn sync(term: &mut Terminal, tab: &mut TermTab, bytes: &[u8]) {
    term.feed(bytes);
    if let Some(batch) = term.take_output() {
        tab.reading.apply(&batch);
    }
    if let Some(frame) = term.take_frame() {
        tab.apply(frame);
    }
    tab.rebuild_reading();
}

fn pair() -> (Terminal, TermTab) {
    let size = Size {
        cols: 12,
        rows: 8,
        ..Size::default()
    };
    let mut term = Terminal::new(12, 8, 30);
    term.set_nonce("test".into());
    let mut tab = TermTab::new(1, size);
    sync(
        &mut term,
        &mut tab,
        b"\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce=test;cmdline=cmd\x07",
    );
    (term, tab)
}

#[test]
fn output_projection_wraps_logical_lines_without_changing_terminal_size() {
    let (mut term, mut tab) = pair();
    sync(
        &mut term,
        &mut tab,
        "abc界defghijkl\r\nsecond\r\n".as_bytes(),
    );
    let size = tab.size;
    let ids: Vec<_> = tab.reading.lines.keys().copied().collect();
    let count = tab
        .rows_from(0, 100)
        .iter()
        .filter(|row| matches!(row, ViewRow::Output(id, _, _) if *id == ids[0]))
        .count();
    assert!(count > 1);
    tab.toggle_output_wrap();
    let count = tab
        .rows_from(0, 100)
        .iter()
        .filter(|row| matches!(row, ViewRow::Output(id, _, _) if *id == ids[0]))
        .count();
    assert_eq!(count, 1);
    assert_eq!(tab.size, size);
    assert_eq!(tab.reading.lines[&ids[1]].number, 2);
}

#[test]
fn projected_selection_maps_to_original_text_without_numbers_or_soft_newlines() {
    let (mut term, mut tab) = pair();
    sync(&mut term, &mut tab, b"abcdefghijklmnop\r\n");
    let id = *tab.reading.lines.keys().next().unwrap();
    tab.selection = Some(super::super::Selection {
        anchor: tab.output_point(id, 0).unwrap(),
        head: tab.output_point(id, 16).unwrap(),
        unit: super::super::Unit::Char,
    });
    assert_eq!(tab.selected_text().unwrap().unwrap(), "abcdefghijklmnop");
    assert_eq!(tab.output_line(id, 6, 12).text, "ghijkl");
}

#[test]
fn an_unterminated_output_keeps_a_separate_native_prompt_and_cursor() {
    let (mut term, mut tab) = pair();
    sync(
        &mut term,
        &mut tab,
        b"last\x1b]133;D;0;nonce=test\x07\x1b]133;A;signed=1\x07$ ",
    );
    let rows = tab.rows_from(0, 100);
    assert!(
        rows.iter()
            .any(|row| matches!(row, ViewRow::Output(_, 0, 4)))
    );
    let cursor = tab.history.1 + u64::from(tab.cursor.row);
    assert!(rows.contains(&ViewRow::Line(cursor)));
    assert_eq!(tab.reading_line(cursor).unwrap().text, "    $");
    assert_eq!(tab.cursor.col, 6);
}

#[test]
fn shell_padding_does_not_hide_the_next_prompt() {
    let (mut term, mut tab) = pair();
    sync(
        &mut term,
        &mut tab,
        b"done\r\n%           \r \r\x1b]133;D;0;nonce=test\x07\x1b]133;A;signed=1\x07$ ",
    );
    let cursor = tab.history.1 + u64::from(tab.cursor.row);
    assert_eq!(tab.reading.lines.len(), 1);
    assert_eq!(tab.reading_line(cursor).unwrap().text, "$");
    assert_eq!(tab.reading_min_col(cursor), 0);
}

#[test]
fn projected_copy_does_not_reveal_concealed_text() {
    let (mut term, mut tab) = pair();
    sync(&mut term, &mut tab, b"ok \x1b[8msecret\x1b[0m\r\n");
    let id = *tab.reading.lines.keys().next().unwrap();
    tab.selection = Some(super::super::Selection {
        anchor: tab.output_point(id, 0).unwrap(),
        head: tab.output_point(id, 9).unwrap(),
        unit: super::super::Unit::Char,
    });
    assert_eq!(tab.selected_text().unwrap().unwrap(), "ok");
}

#[test]
fn a_live_tail_keeps_its_cursor_then_returns_to_the_grid_for_input() {
    let (mut term, mut tab) = pair();
    sync(&mut term, &mut tab, b"Type ok: ");
    let row = tab
        .rows_from(0, 100)
        .into_iter()
        .find(|row| matches!(row, ViewRow::Output(..)))
        .unwrap();
    let ViewRow::Output(id, from, to) = row else {
        unreachable!()
    };
    let last = tab
        .rows_from(0, 100)
        .into_iter()
        .rev()
        .find(|row| matches!(row, ViewRow::Output(..)))
        .unwrap();
    let ViewRow::Output(_, tail_from, tail_to) = last else {
        unreachable!()
    };
    assert!(tab.output_cursor(id, tail_from, tail_to).is_some());
    assert!(to > from);
    term.user_input();
    sync(&mut term, &mut tab, b"ok");
    assert!(tab.reading.interactive);
    assert!(
        !tab.rows_from(0, 100)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    assert_eq!(tab.cursor.col, 11);
    assert!(term.screen_text().contains("Type ok: ok"));
}

#[test]
fn drawing_an_older_wrapped_row_does_not_subtract_a_newer_cursor_offset() {
    let (mut term, mut tab) = pair();
    sync(&mut term, &mut tab, b"abcdefghijklmnop\r\nx");
    for row in tab.rows_from(0, 100) {
        if let ViewRow::Output(id, from, to) = row {
            tab.output_cursor(id, from, to);
        }
    }
}

#[test]
fn a_cursor_at_the_reading_edge_has_a_visible_continuation() {
    let (mut term, mut tab) = pair();
    sync(&mut term, &mut tab, b"abcdef");
    let last = tab
        .rows_from(0, 100)
        .into_iter()
        .rev()
        .find(|row| matches!(row, ViewRow::Output(..)))
        .unwrap();
    let ViewRow::Output(id, from, to) = last else {
        unreachable!()
    };
    assert_eq!((from, to), (6, 6));
    assert_eq!(tab.output_cursor(id, from, to), Some(0));
}

#[test]
fn alternate_screen_has_no_output_projection() {
    let (mut term, mut tab) = pair();
    sync(&mut term, &mut tab, b"one\r\n\x1b[?1049hfull screen");
    assert!(
        !tab.rows_from(0, 100)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
    sync(&mut term, &mut tab, b"\x1b[?1049l");
    assert!(
        tab.rows_from(0, 100)
            .iter()
            .any(|row| matches!(row, ViewRow::Output(..)))
    );
}
