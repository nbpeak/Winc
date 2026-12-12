use super::*;

fn pane() -> FilterTab {
    let mut pane = FilterTab::new(1, 10, "test".into(), Rect::new(0.0, 0.0, 400.0, 300.0));
    pane.query = "error".into();
    pane
}

fn line(id: u64, command: u64, revision: u64, text: &str) -> OutputLine {
    OutputLine {
        id,
        command,
        number: id,
        revision,
        text: text.into(),
        trusted: true,
        ..OutputLine::default()
    }
}

#[test]
fn keyword_results_keep_command_groups_and_update_progress_in_place() {
    let mut pane = pane();
    pane.accept(&line(1, 1, 1, "INFO first"), true);
    pane.accept(&line(2, 1, 1, "ERROR 10%"), true);
    pane.accept(&line(3, 2, 1, "error 中文"), true);
    assert_eq!(pane.results.len(), 2);
    assert_eq!(pane.results[&2].line.number, 2);
    assert_eq!(pane.results[&3].line.command, 2);
    pane.accept(&line(2, 1, 2, "Error 20%"), true);
    assert_eq!(pane.results.len(), 2);
    assert_eq!(pane.results[&2].line.text, "Error 20%");
    pane.accept(&line(2, 1, 3, "success"), true);
    assert!(!pane.results.contains_key(&2));
}

#[test]
fn source_removal_freezes_results_but_rewrites_withdraw_them() {
    let mut pane = pane();
    pane.accept(&line(1, 1, 1, "error retained"), true);
    pane.accept(&line(2, 1, 1, "error rewritten"), true);
    pane.batch(&OutputBatch {
        sequence: 2,
        first: 3,
        withdrawn: vec![2],
        ..OutputBatch::default()
    });
    assert_eq!(pane.results.len(), 1);
    assert!(!pane.results[&1].available);
    assert_eq!(pane.results[&1].line.text, "error retained");
    let mut whole = line(3, 2, 1, "error prefix with a retained suffix");
    whole.complete = true;
    pane.accept(&whole, true);
    let mut partial = whole.clone();
    partial.text = "retained suffix".into();
    partial.spans = vec![winc_pty::output::OutputSpan {
        row: 10,
        reference: winc_pty::output::OutputRef {
            id: 3,
            offset: 18,
            ..Default::default()
        },
    }];
    pane.accept(&partial, true);
    assert_eq!(pane.results[&3].line.text, whole.text);
    assert!(!pane.results[&3].available);
}

#[test]
fn clearing_results_excludes_unchanged_history_but_allows_new_revisions() {
    let mut pane = pane();
    pane.cutoff.insert(1, 2);
    pane.accept(&line(1, 1, 2, "error before clear"), true);
    assert!(pane.results.is_empty());
    pane.accept(&line(1, 1, 3, "error after clear"), true);
    pane.accept(&line(2, 1, 1, "error new line"), true);
    assert_eq!(pane.results.len(), 2);
    pane.query.clear();
    pane.accept(&line(2, 1, 2, "error"), true);
    assert!(!pane.results.contains_key(&2));
}

#[test]
fn incomplete_capture_is_not_presented_as_a_complete_match() {
    let mut pane = pane();
    pane.accept(&line(1, 1, 1, "error before overflow"), true);
    let mut lost = line(1, 1, 2, "error partial");
    lost.truncated = true;
    pane.accept(&lost, true);
    assert!(pane.results.is_empty());
    pane.accept(&line(2, 1, 1, "error old update"), true);
    pane.batch(&OutputBatch {
        sequence: 2,
        first: 2,
        gap: true,
        ..OutputBatch::default()
    });
    assert!(pane.results.is_empty());
    assert!(pane.limited && pane.scanning.is_some());
}

#[test]
fn result_limits_drop_oldest_and_report_the_loss() {
    let mut pane = pane();
    for id in 1..=4 {
        pane.accept(&line(id, 1, 1, "error"), true);
    }
    pane.trim(2, 9);
    assert_eq!(pane.results.keys().copied().collect::<Vec<_>>(), [4]);
    assert!(pane.limited);
    assert_eq!(pane.bytes, 5);
}
