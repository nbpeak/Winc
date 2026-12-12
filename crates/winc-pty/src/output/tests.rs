use crate::{Terminal, protocol::Size};

mod coordinates;

fn terminal(cols: usize, rows: usize, history: usize) -> Terminal {
    let mut term = Terminal::new(cols, rows, history);
    term.set_nonce("test".into());
    term.feed(
        b"\x1b]133;A;signed=1\x07$ \x1b]133;B\x07cmd\r\n\x1b]133;C;nonce=test;cmdline=cmd\x07",
    );
    term
}

#[test]
fn logical_output_preserves_unterminated_text_before_the_next_prompt() {
    let mut term = terminal(40, 6, 8);
    term.feed(b"first\r\n\r\nlast\x1b]133;D;0;nonce=test\x07\x1b]133;A;signed=1\x07$ ");
    let batch = term.take_output().unwrap();
    assert_eq!(
        batch
            .lines
            .iter()
            .map(|line| (line.number, line.text.as_str(), line.complete, line.trusted))
            .collect::<Vec<_>>(),
        vec![
            (1, "first", true, true),
            (2, "", true, true),
            (3, "last", true, true)
        ]
    );
    term.feed(b"next\r\n\x1b]133;C;nonce=test;cmdline=next\x07again\r\n");
    let batch = term.take_output().unwrap();
    assert_eq!(batch.lines.last().unwrap().number, 1);
    assert_eq!(batch.lines.last().unwrap().text, "again");
}

#[test]
fn shell_prompt_padding_is_not_an_output_line() {
    let mut term = terminal(20, 6, 8);
    term.feed(
        b"done\r\n%                   \r \r\x1b]133;D;0;nonce=test\x07\x1b]133;A;signed=1\x07$ ",
    );
    let batch = term.take_output().unwrap();
    assert_eq!(
        batch
            .lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>(),
        ["done"]
    );
    assert_eq!(batch.lines[0].number, 1);
    assert!(!batch.withdrawn.is_empty());
}

#[test]
fn logical_output_survives_soft_wrap_resize_and_progress_overwrite() {
    let mut term = terminal(6, 5, 8);
    term.feed("abc界defghi\r\n10%\r20%".as_bytes());
    let batch = term.take_output().unwrap();
    assert_eq!(batch.lines[0].text, "abc界defghi");
    assert_eq!(batch.lines[1].text, "20%");
    let id = batch.lines[1].id;
    term.resize(Size {
        cols: 12,
        rows: 5,
        ..Size::default()
    });
    term.feed(b"\r100%\x1b[K\r\n");
    let batch = term.take_output().unwrap();
    let line = batch.lines.iter().find(|line| line.id == id).unwrap();
    assert_eq!(line.text, "100%");
    assert_eq!(line.number, 2);
    assert!(line.complete);
}

#[test]
fn empty_output_lines_keep_their_identity_through_reflow() {
    let mut term = terminal(20, 8, 10);
    term.feed(b"first-long-output\r\n\r\nthird\r\n");
    let before = term.take_output().unwrap();
    let blank = before
        .lines
        .iter()
        .find(|line| line.number == 2)
        .unwrap()
        .id;
    term.resize(Size {
        cols: 8,
        rows: 8,
        ..Size::default()
    });
    let after = term.take_output().unwrap();
    assert!(!after.removed.contains(&blank));
    assert!(after.lines.iter().any(|line| line.id == blank
        && line.number == 2
        && line.text.is_empty()
        && !line.spans.is_empty()));
}

#[test]
fn logical_output_keeps_count_after_clear_and_history_eviction() {
    let mut term = terminal(12, 2, 1);
    term.feed(b"one\r\ntwo\r\nthree\r\n");
    let batch = term.take_output().unwrap();
    assert!(batch.lines.iter().any(|line| line.number == 3));
    assert!(!batch.removed.is_empty());
    term.clear();
    term.feed(b"four\r\n");
    let batch = term.take_output().unwrap();
    assert_eq!(batch.lines.last().unwrap().number, 4);
    assert_eq!(batch.lines.last().unwrap().text, "four");
}

#[test]
fn clearing_a_live_tail_keeps_its_logical_line_and_counter() {
    let mut term = terminal(20, 6, 8);
    term.feed(b"old\r\npart");
    let before = term.take_output().unwrap();
    let tail = before
        .lines
        .iter()
        .find(|line| line.number == 2)
        .unwrap()
        .id;
    term.clear();
    term.feed(b"ial\r\nnext\r\n");
    let after = term.take_output().unwrap();
    assert!(
        after
            .lines
            .iter()
            .any(|line| line.id == tail && line.number == 2 && line.text == "partial")
    );
    assert!(
        after
            .lines
            .iter()
            .any(|line| line.number == 3 && line.text == "next")
    );
}

#[test]
fn logical_output_uses_decoded_visible_text_and_ignores_alternate_screen() {
    let mut term = terminal(40, 6, 8);
    let bytes = "错\x1b[31m误\x1b[0m \x1b[8msecret\x1b[0m\r\n".as_bytes();
    for byte in bytes {
        term.feed(&[*byte]);
    }
    let batch = term.take_output().unwrap();
    assert_eq!(batch.lines[0].text, "错误");
    term.feed(b"\x1b[?1049hprivate fullscreen\x1b[?1049l");
    assert!(term.take_output().is_none());
    term.feed(b"visible\r\n");
    assert_eq!(
        term.take_output().unwrap().lines.last().unwrap().text,
        "visible"
    );
}

#[test]
fn logical_output_falls_back_on_cursor_addressing_and_does_not_invent_trust() {
    let mut term = terminal(40, 6, 8);
    term.feed(b"progress\r\n\x1b[1Arewritten");
    let batch = term.take_output().unwrap();
    assert!(batch.interactive);
    assert!(!batch.withdrawn.is_empty());
    let mut plain = Terminal::new(40, 6, 8);
    plain.feed(b"$ fake prompt\r\nunknown\r\n");
    assert!(
        plain
            .take_output()
            .unwrap()
            .lines
            .iter()
            .all(|line| !line.trusted)
    );
}

#[test]
fn clearing_alternate_history_preserves_primary_output_metadata() {
    let mut term = terminal(12, 3, 3);
    term.feed(b"one\r\ntwo\r\nthree\r\nfour\r\n");
    let before = term.take_output().unwrap();
    let last = before
        .lines
        .iter()
        .find(|line| line.number == 4)
        .unwrap()
        .id;
    term.feed(b"\x1b[?1049hfull screen");
    term.clear();
    assert!(term.screen_text().contains("full screen"));
    let batch = term.take_output().unwrap();
    assert!(!batch.removed.contains(&last));
    term.feed(b"\x1b[?1049l");
    assert!((0..term.rows()).any(|row| term.line(row).output.id == last));
}

#[test]
fn index_controls_create_lines_and_prompt_only_integration_stays_unidentified() {
    let mut term = terminal(20, 8, 8);
    term.feed(b"one\x1bEtwo\r\x1bDthree\r\n");
    let batch = term.take_output().unwrap();
    assert_eq!(
        batch
            .lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>(),
        ["one", "two", "three"]
    );
    term.feed(b"\x1b]133;D;0;nonce=test\x07\x1b]133;A;commands=0\x07$ ");
    term.user_input();
    term.feed(b"cmd\r\nerror untracked\r\n");
    let batch = term.take_output().unwrap();
    assert!(!batch.tracked);
    assert!(
        batch
            .lines
            .iter()
            .any(|line| line.text == "error untracked" && !line.trusted && line.command == 0)
    );
}

#[test]
fn a_split_emoji_widening_at_the_margin_is_recorded_once() {
    let mut term = terminal(4, 5, 8);
    term.feed("abc❤".as_bytes());
    term.take_output();
    term.feed("\u{fe0f}x\r\n".as_bytes());
    let batch = term.take_output().unwrap();
    assert!(
        batch
            .lines
            .iter()
            .any(|line| line.text == "abc❤️x" && line.number == 1)
    );
}

#[test]
fn resizing_a_live_line_does_not_change_its_content_revision_or_append_at_the_start() {
    let mut term = terminal(20, 8, 10);
    term.feed(b"abcdefghijklmnop");
    let before = term.take_output().unwrap();
    let line = &before.lines[0];
    term.resize(Size {
        cols: 8,
        rows: 8,
        ..Size::default()
    });
    let resized = term.take_output().unwrap();
    let same = resized
        .lines
        .iter()
        .find(|next| next.id == line.id)
        .unwrap();
    assert_eq!(same.revision, line.revision);
    assert_eq!(same.text, line.text);
    term.feed(b"q\r\n");
    let after = term.take_output().unwrap();
    assert!(
        after
            .lines
            .iter()
            .any(|next| next.id == line.id && next.text == "abcdefghijklmnopq")
    );
}

#[test]
fn oversized_lines_and_overflowed_updates_are_explicit() {
    let mut output = super::Output::new(1);
    output.max_cells = 8;
    output.begin("test".into(), true);
    let id = output.line().unwrap();
    output.update(id, 0, vec!["x".into(); 9]);
    let batch = output.take(&[(id, vec![])].into()).unwrap();
    assert!(batch.limited && batch.lines[0].truncated && batch.lines[0].text.is_empty());
    assert_eq!(output.cells, 0);
    output.begin("".into(), false);
    for _ in 0..4 {
        let id = output.line().unwrap();
        output.update(id, 0, vec!["x".into()]);
        output.suspend(std::iter::once(id));
    }
    let batch = output.take(&Default::default()).unwrap();
    assert!(batch.gap && batch.limited);
    assert!(batch.withdrawn.len() <= 2);
}

#[test]
fn logical_output_limits_are_explicit_and_keep_the_command_counter() {
    let mut output = super::Output::new(2);
    output.max_cells = 8;
    output.begin("test".into(), true);
    for _ in 0..3 {
        let id = output.line().unwrap();
        output.update(id, 0, vec!["x".into(); 4]);
        output.newline();
    }
    let batch = output
        .take(&[(1, vec![]), (2, vec![]), (3, vec![])].into())
        .unwrap();
    assert!(batch.limited);
    assert_eq!(
        batch
            .lines
            .iter()
            .map(|line| line.number)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    assert!(output.cells <= 8);
}
