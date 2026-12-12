use super::*;
use crate::app::terminal::filter::{FILTER_ROW, FilterHit};

fn fixture(initial: usize) -> (App, winc_pty::Terminal, u16) {
    let mut app = blank_app(false);
    let mut term = show_terminal(&mut app, "");
    let source = app.terminal.tab().unwrap().id;
    let output: String = (1..=initial)
        .map(|i| format!("ERROR row-{i:03}\r\n"))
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
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    draw(&mut app);
    (app, term, source)
}

fn latest_visible(app: &App) -> bool {
    let pane = &app.terminal_filters.panes[0];
    let latest = *pane.results.keys().next_back().unwrap();
    pane.hits
        .iter()
        .any(|(rect, hit)| *hit == FilterHit::Row(latest) && rect.h >= FILTER_ROW)
}

#[test]
fn filter_underfilled_to_overflow_shows_newest() {
    let (mut app, mut term, source) = fixture(1);
    assert!(latest_visible(&app));
    let output: String = (2..=60).map(|i| format!("ERROR row-{i:03}\r\n")).collect();
    deliver(&mut app, &mut term, source, &output);
    draw(&mut app);
    assert_eq!(
        app.terminal_filters.panes[0].results.len(),
        60,
        "data append must succeed independently of viewport"
    );
    assert!(
        latest_visible(&app),
        "latest matching row is stored but not fully visible after first overflow"
    );
}

#[test]
fn filter_append_while_at_bottom_shows_newest() {
    let (mut app, mut term, source) = fixture(60);
    let rect = app.terminal_filters.panes[0].rect;
    let at = (rect.x + 80.0, rect.y + 60.0);
    app.terminal_filter_wheel(at, 0.0, 100_000.0);
    draw(&mut app);
    assert!(latest_visible(&app));
    let before = app.terminal_filters.panes[0].scroll;
    deliver(&mut app, &mut term, source, "ERROR newest\r\n");
    draw(&mut app);
    assert_eq!(app.terminal_filters.panes[0].results.len(), 61);
    assert!(
        latest_visible(&app),
        "newest row remains below viewport; scroll before={before}, after={}",
        app.terminal_filters.panes[0].scroll
    );
}

#[test]
fn filter_overflow_has_usable_vertical_scrollbar() {
    let (mut app, _, _) = fixture(60);
    let pane = &app.terminal_filters.panes[0];
    let rect = pane.rect;
    app.pointer.mouse = (rect.right() - 3.0, rect.y + 40.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert!(
        matches!(app.pointer.drag, Drag::Scrollbar { .. }),
        "overflowing filter body has no draggable scrollbar at its right edge"
    );
}

#[test]
fn filter_scrolling_up_pauses_follow_and_dragging_to_bottom_resumes_it() {
    let (mut app, mut term, source) = fixture(60);
    let rect = app.terminal_filters.panes[0].rect;
    let at = (rect.x + 80.0, rect.y + 60.0);
    // Horizontal position is independent of vertical movement and incoming matches.
    app.terminal_filters.panes[0].horizontal = 48.0;
    let target = app.scroll_target_at(at.0, at.1);
    app.scroll_target_by(target, at, false, (0.0, 120.0));
    draw(&mut app);
    let pane = &app.terminal_filters.panes[0];
    assert!(!pane.following);
    let top = pane.hits[0].1;
    let scroll = pane.scroll;
    deliver(
        &mut app,
        &mut term,
        source,
        "ERROR appended-while-reading\r\n",
    );
    draw(&mut app);
    let pane = &app.terminal_filters.panes[0];
    assert_eq!(pane.results.len(), 61);
    assert_eq!(pane.scroll, scroll);
    assert_eq!(pane.hits[0].1, top);
    assert_eq!(pane.horizontal, 48.0);
    assert!(!latest_visible(&app));
    let (track, position, content) = pane.scrollbar();
    let thumb = crate::layout::scrollbar_thumb(track, position, content).unwrap();
    app.pointer.mouse = (track.right() - 3.0, thumb.y + 4.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert!(matches!(app.pointer.drag, Drag::Scrollbar { .. }));
    app.on_mouse_move(track.right() - 3.0, track.bottom() - thumb.h + 4.0);
    app.on_mouse_up(winit::event::MouseButton::Left);
    draw(&mut app);
    assert!(app.terminal_filters.panes[0].following);
    assert!(latest_visible(&app));
    deliver(&mut app, &mut term, source, "ERROR followed-again\r\n");
    draw(&mut app);
    assert!(latest_visible(&app));
    assert_eq!(app.terminal_filters.panes[0].horizontal, 48.0);
}

#[test]
fn result_tab_following_and_horizontal_positions_are_independent() {
    let (mut app, mut term, source) = fixture(60);
    let rect = app.terminal_filters.panes[0].rect;
    app.terminal_filter_wheel((rect.x + 80.0, rect.y + 60.0), 0.0, -120.0);
    app.terminal_filters.panes[0].horizontal = 40.0;
    let first = app.terminal_filters.panes[0].id;
    let position = app.terminal_filters.panes[0].scroll;
    app.terminal_filters.active = None;
    let tab = app.terminal.tab_mut().unwrap();
    let id = *tab.reading.lines.keys().next_back().unwrap();
    tab.selection = Some(Selection {
        anchor: tab.output_point(id, 0).unwrap(),
        head: tab.output_point(id, 5).unwrap(),
        unit: Unit::Char,
    });
    app.open_terminal_filter();
    while app.terminal_filter_tick() {}
    draw(&mut app);
    assert_eq!(app.terminal_filters.panes.len(), 2);
    app.terminal_filters.panes[1].horizontal = 80.0;
    deliver(&mut app, &mut term, source, "ERROR added-in-background\r\n");
    draw(&mut app);
    assert!(!app.terminal_filters.panes[0].following);
    assert_eq!(app.terminal_filters.panes[0].scroll, position);
    assert_eq!(app.terminal_filters.panes[0].horizontal, 40.0);
    assert!(app.terminal_filters.panes[1].following);
    assert_eq!(app.terminal_filters.panes[1].horizontal, 80.0);
    let button = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::FilterTab(first))
        .unwrap()
        .0;
    click(&mut app, (button.x + 12.0, button.y + 8.0));
    draw(&mut app);
    assert_eq!(app.terminal_filters.active, Some(first));
    assert_eq!(app.terminal_filters.panes[0].scroll, position);
    assert_eq!(app.terminal_filters.panes[0].horizontal, 40.0);
}
