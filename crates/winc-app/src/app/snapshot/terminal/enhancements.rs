use super::*;
mod coordinates;
mod line_numbers;
#[cfg(test)]
mod scrolling;
use crate::app::terminal::{HeaderHit, Tool};
use crate::app::terminal::{Selection, Unit};

fn deliver(app: &mut App, term: &mut winc_pty::Terminal, id: u16, text: &str) {
    term.feed(text.as_bytes());
    if let Some(batch) = term.take_output() {
        app.terminal_message(FromHelper::Output { tab: id, batch });
    }
    if let Some(frame) = term.take_frame() {
        app.terminal_message(FromHelper::Frame { tab: id, frame });
    }
    if let Some(blocks) = term.take_blocks() {
        app.terminal_blocks(id, blocks, false);
    }
}

fn select(app: &mut App, keyword: &str) {
    let tab = app.terminal.tab_mut().unwrap();
    let line = tab
        .reading
        .lines
        .values()
        .find(|line| line.text.contains(keyword))
        .unwrap();
    let from = line.text.find(keyword).unwrap();
    let anchor = tab.output_point(line.id, from).unwrap();
    let head = tab.output_point(line.id, from + keyword.len()).unwrap();
    tab.selection = Some(Selection {
        anchor,
        head,
        unit: Unit::Char,
    });
}

#[test]
fn terminal_enhancement_toolbar_keeps_direct_actions_in_a_narrow_panel() {
    let dir = sample_folder("terminal-enhancement-tools");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    app.frame.renderer = Some(offscreen(&app, (640.0, 480.0), SCALE));
    app.relayout();
    draw(&mut app);
    let rects: Vec<_> = [Tool::Find, Tool::Clear, Tool::Wrap, Tool::LineNumbers]
        .into_iter()
        .map(|tool| {
            app.hits
                .terminal
                .iter()
                .find(|(_, hit)| *hit == HeaderHit::Tool(tool))
                .unwrap()
                .0
        })
        .collect();
    assert!(rects.windows(2).all(|pair| pair[0].right() <= pair[1].x));
    assert!(
        rects
            .iter()
            .all(|rect| rect.w > 0.0 && rect.x >= 0.0 && rect.right() <= 640.0)
    );
    let size = app.terminal.tab().unwrap().size;
    click(&mut app, (rects[0].x + 4.0, rects[0].y + 4.0));
    assert_eq!(app.focus, Focus::TerminalFind);
    app.close_terminal_find();
    click(&mut app, (rects[2].x + 4.0, rects[2].y + 4.0));
    assert!(!app.terminal.tab().unwrap().reading.wrap);
    assert_eq!(app.terminal.tab().unwrap().size, size);
}

fn find_toolbar_toggle(terminal_focused: bool) {
    let mut app = blank_app(false);
    show_terminal(&mut app, "$ ");
    draw(&mut app);
    let find_button = |app: &App| {
        let rect = app
            .hits
            .terminal
            .iter()
            .find(|(_, hit)| *hit == HeaderHit::Tool(Tool::Find))
            .unwrap()
            .0;
        (rect.x + 4.0, rect.y + 4.0)
    };
    let at = find_button(&app);
    click(&mut app, at);
    draw(&mut app);
    assert!(app.terminal_find_bar().is_some());
    assert_eq!(app.focus, Focus::TerminalFind);
    if terminal_focused {
        let at = cell_center(&app, 1, 1);
        click(&mut app, at);
        assert_eq!(app.focus, Focus::Terminal);
        assert!(app.terminal_find_bar().is_some());
    }
    let at = find_button(&app);
    click(&mut app, at);
    draw(&mut app);
    assert!(
        app.terminal_find_bar().is_none(),
        "second toolbar click must close the visible find bar"
    );
    assert_eq!(app.focus, Focus::Terminal);
    let at = find_button(&app);
    click(&mut app, at);
    draw(&mut app);
    assert!(app.terminal_find_bar().is_some());
    assert_eq!(app.focus, Focus::TerminalFind);
}

#[test]
fn find_toolbar_toggles_when_find_field_has_focus() {
    find_toolbar_toggle(false);
}

#[test]
fn find_toolbar_toggles_when_terminal_has_focus() {
    find_toolbar_toggle(true);
}

#[test]
fn filter_button_requires_selection_and_opens_a_terminal_result_tab() {
    let mut app = blank_app(false);
    let mut term = show_terminal(&mut app, "");
    let source = app.terminal.tab().unwrap().id;
    deliver(
        &mut app,
        &mut term,
        source,
        &format!(
            "\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce={NONCE};cmdline=cmd\x07ERROR first\r\nINFO other\r\n"
        ),
    );
    assert!(!app.terminal_tool_enabled(Tool::Filter));
    app.press_terminal_tool(Tool::Filter);
    assert!(app.terminal_filters.panes.is_empty());
    select(&mut app, "ERROR");
    assert!(app.terminal_tool_enabled(Tool::Filter));
    draw(&mut app);
    let button = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tool(Tool::Filter))
        .unwrap()
        .0;
    click(&mut app, (button.x + 8.0, button.y + 8.0));
    while app.terminal_filter_tick() {}
    draw(&mut app);
    assert!(app.terminal_filter_shown());
    assert_eq!(app.focus, Focus::TerminalResults);
    let pane = &app.terminal_filters.panes[0];
    assert_eq!(pane.keyword, "ERROR");
    assert_eq!(pane.query, "error");
    assert_eq!(pane.results.len(), 1);
    assert!(
        app.hits
            .terminal
            .iter()
            .any(|(_, hit)| *hit == HeaderHit::FilterTab(pane.id))
    );
    assert_eq!(pane.rect, app.terminal_filter_rect());
    assert!(!app.terminal_tool_enabled(Tool::Filter));
    let source_tab = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tab(0))
        .unwrap()
        .0;
    click(&mut app, (source_tab.x + 12.0, source_tab.y + 8.0));
    assert!(!app.terminal_filter_shown());
    assert_eq!(app.focus, Focus::Terminal);
    app.terminal.tab_mut().unwrap().selection = None;
    assert!(!app.terminal_tool_enabled(Tool::Filter));
}

#[test]
fn filter_rows_use_the_full_body_and_keep_selection_copy_and_scroll() {
    use crate::app::terminal::filter::{FILTER_ROW, FilterHit};

    let mut app = blank_app(false);
    let mut term = show_terminal(&mut app, "");
    let source = app.terminal.tab().unwrap().id;
    let output: String = (1..=60)
        .map(|i| format!("ERROR row-{i:02} {} RIGHT_END 中文\r\n", "long".repeat(50)))
        .collect();
    deliver(
        &mut app,
        &mut term,
        source,
        &format!(
            "\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce={NONCE};cmdline=cmd\x07{output}"
        ),
    );
    let tab = app.terminal.tab_mut().unwrap();
    let id = *tab.reading.lines.keys().next_back().unwrap();
    tab.selection = Some(Selection {
        anchor: tab.output_point(id, 0).unwrap(),
        head: tab.output_point(id, 5).unwrap(),
        unit: Unit::Char,
    });
    assert_eq!(app.terminal_filter_keyword().as_deref(), Some("ERROR"));
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    draw(&mut app);
    let rect = app.terminal_filters.panes[0].rect;
    app.terminal_filter_wheel((rect.x + 80.0, rect.y + 60.0), 0.0, -100_000.0);
    draw(&mut app);
    let pane = &app.terminal_filters.panes[0];
    assert_eq!(pane.results.len(), 60);
    // Only the retained command group precedes the first result row.
    assert_eq!(pane.hits[0].0.y, pane.rect.y + FILTER_ROW);
    assert_eq!(
        pane.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.h > 0.0)
            .unwrap()
            .0
            .bottom(),
        pane.rect.bottom()
    );
    let (row, FilterHit::Row(id)) = pane.hits[0];
    click(&mut app, (row.x + 60.0, row.y + 8.0));
    assert_eq!(app.terminal_filters.panes[0].selected, Some(id));
    assert!(app.run_action(crate::keymap::Action::Copy));
    let copied = app.clipboard.copied.as_deref().unwrap();
    assert!(copied.starts_with("ERROR row-01 "));
    assert!(copied.ends_with("RIGHT_END 中文"));
    assert!(app.run_action(crate::keymap::Action::SelectAll));
    assert!(app.run_action(crate::keymap::Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref().unwrap().lines().count(), 60);
    let at = (row.x + 60.0, row.y + 8.0);
    let target = app.scroll_target_at(at.0, at.1);
    app.scroll_target_by(target, at, false, (-200.0, 0.0));
    assert!(app.terminal_filters.panes[0].horizontal > 0.0);
    app.scroll_target_by(target, at, false, (0.0, -240.0));
    draw(&mut app);
    let pane = &app.terminal_filters.panes[0];
    assert!(pane.scroll > 0);
    // The old toolbar area now selects results rather than clearing them.
    let (row, FilterHit::Row(id)) = pane.hits[1];
    click(&mut app, (row.x + 20.0, row.y + 8.0));
    assert_eq!(app.terminal_filters.panes[0].selected, Some(id));
    assert_eq!(app.terminal_filters.panes[0].results.len(), 60);
    app.scroll_target_by(target, at, false, (0.0, -100_000.0));
    draw(&mut app);
    let pane = &app.terminal_filters.panes[0];
    let last = pane
        .hits
        .iter()
        .rev()
        .find(|(rect, _)| rect.h > 0.0)
        .unwrap();
    assert_eq!(
        last.1,
        FilterHit::Row(*pane.results.keys().next_back().unwrap())
    );
    assert_eq!(
        last.0.h, FILTER_ROW,
        "the last result must scroll fully into view"
    );
}

#[test]
fn closing_the_last_source_keeps_the_frozen_result_tab_visible() {
    let mut app = blank_app(false);
    let mut term = show_terminal(&mut app, "");
    let source = app.terminal.tab().unwrap().id;
    deliver(
        &mut app,
        &mut term,
        source,
        &format!(
            "\x1b]133;A;signed=1\x07$ cmd\r\n\x1b]133;C;nonce={NONCE};cmdline=cmd\x07ERROR retained\r\n\x1b]133;D;0;nonce={NONCE}\x07\x1b]133;A;signed=1\x07$ "
        ),
    );
    select(&mut app, "ERROR");
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    app.close_terminal_tab_shown(0);
    app.terminal_filter_tick();
    draw(&mut app);
    assert!(app.terminal.tabs.is_empty());
    assert!(app.terminal_filter_shown());
    assert!(app.bottom_has_content(crate::app::workspace::bottom::Page::Terminal));
    assert!(app.terminal_filters.panes[0].closed);
    assert_eq!(app.terminal_filters.panes[0].results.len(), 1);
    assert!(
        app.hits
            .terminal
            .iter()
            .any(|(_, hit)| matches!(hit, HeaderHit::FilterTab(_)))
    );
}

#[test]
fn result_tabs_receive_background_matches_and_close_without_stopping_the_source() {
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
    select(&mut app, "ERROR");
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    add_tab(&mut app, "other", "unrelated");
    deliver(
        &mut app,
        &mut term,
        source,
        "error second\r\nINFO not included\r\n",
    );
    assert_eq!(app.terminal_filters.panes[0].results.len(), 2);
    assert_eq!(app.terminal_filters.panes[0].source, source);
    let tabs = app.terminal.tabs.len();
    app.close_terminal_filter();
    assert_eq!(app.terminal.tabs.len(), tabs);
    deliver(&mut app, &mut term, source, "ERROR still running\r\n");
    let source_tab = app
        .terminal
        .tabs
        .iter()
        .find(|tab| tab.id == source)
        .unwrap();
    assert!(source_tab.ended.is_none());
    assert!(
        source_tab
            .reading
            .lines
            .values()
            .any(|line| line.text == "ERROR still running")
    );
    app.activate_terminal_menu_target(source);
    select(&mut app, "ERROR");
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    app.terminal.tabs.retain(|tab| tab.id != source);
    app.terminal.active = 0;
    app.terminal_filter_tick();
    assert!(app.terminal_filters.panes[0].closed);
    assert_eq!(app.terminal_filters.panes[0].results.len(), 3);
    assert!(
        app.terminal_filters.panes[0]
            .results
            .values()
            .all(|row| !row.available)
    );
}
