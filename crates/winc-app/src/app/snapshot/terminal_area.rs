use super::*;
use crate::app::terminal::{Dock, HeaderHit, TermTab};
use crate::app::workspace::bottom::Page;
use winc_pty::protocol::{Event, FromHelper, Line, ToHelper};

fn terminal_app(name: &str) -> (App, PathBuf, DocumentId) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("short.rs"), false);
    let file = app.editor.active().unwrap().id;
    app.config.terminal_enabled = Some(true);
    app.select_bottom(Page::Terminal, false);
    let mut tab = TermTab::new(1, app.terminal_size());
    tab.name = "保留会话".into();
    tab.rows[0] = Line {
        text: "保留输出".into(),
        ..Line::default()
    };
    app.terminal.tabs.push(tab);
    app.focus = Focus::Terminal;
    paint(&mut app);
    (app, dir, file)
}

fn panel_tab(app: &App) -> Rect {
    app.hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tab(0))
        .unwrap()
        .0
}

fn drag(app: &mut App, from: Rect, to: (f32, f32)) {
    let start = (from.x + 12.0, from.y + from.h / 2.0);
    app.pointer.last_click = None;
    app.on_mouse_move(start.0, start.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(to.0, to.1);
    paint(app);
    app.on_mouse_up(MouseButton::Left);
    paint(app);
}

#[test]
fn terminal_copy_and_paste_follow_the_find_focus() {
    use super::editor::navigation::press;
    use crate::keymap::KeyCode::Char;
    use_vscode_keys();
    let (mut app, dir, _) = terminal_app("terminal-find-paste");
    app.set_clipboard("不存在的文字".into(), false);
    assert!(press(&mut app, &["term"], Char('f')));
    assert_eq!(app.focus, Focus::TerminalFind);
    assert!(press(&mut app, &["term"], Char('v')));
    assert_eq!(
        app.terminal.find.as_ref().unwrap().field.text(),
        "不存在的文字"
    );
    assert!(press(&mut app, &["term"], Char('a')));
    app.set_clipboard("原剪贴板".into(), false);
    assert!(press(&mut app, &["term"], Char('c')));
    assert_eq!(app.clipboard.copied.as_deref(), Some("不存在的文字"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_editor_move_preserves_output_scrollback_and_internal_split() {
    let (mut app, dir, file) = terminal_app("terminal-editor-move");
    let log = app.attach_recording_helper(&dir);
    let size = app.terminal_size();
    crate::app::terminal::insert_pane(&mut app.terminal.tabs, 0, TermTab::new(2, size));
    app.terminal.tabs[0].share = 3.0;
    let first = &mut app.terminal.tabs[0].split.as_mut().unwrap().others[0];
    first.history = (0, 100);
    first.scroll = 3;
    first.scroll_frac = 0.25;
    first.cwd = b"/retained/cwd".to_vec();
    let shares = app.terminal.tab().unwrap().pane_shares();
    app.move_terminal_to_editor();
    app.move_terminal_to_panel();
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().id, file);
    assert_eq!(app.editor.documents.len(), 1);
    assert!(app.terminal.primary.open);
    assert_eq!(app.terminal.editor_document(), None);
    assert_eq!(app.terminal.tab().unwrap().pane_shares(), shares);
    let retained = app
        .terminal
        .tab()
        .unwrap()
        .panes()
        .find(|tab| tab.id == 1)
        .unwrap();
    assert_eq!(retained.rows[0].text, "保留输出");
    assert_eq!(
        (retained.history, retained.scroll, retained.scroll_frac),
        ((0, 100), 3, 0.25)
    );
    assert_eq!(retained.cwd, b"/retained/cwd");
    assert!(
        !app.sent_to_helper(&log)
            .iter()
            .any(|message| matches!(message, ToHelper::Spawn { .. } | ToHelper::Close { .. }))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reopening_a_project_migrates_an_editor_shell_without_duplicate_documents() {
    use winc_config::{TerminalEditor, TerminalGroup};
    let (mut previous, dir, _) = terminal_app("terminal-editor-project-restore");
    let root = previous.editor.root().unwrap().to_path_buf();
    previous.remember_session();
    let mut session = previous.state.session_for(&root).unwrap().clone();
    session.bottom = None;
    session.terminal.as_mut().unwrap().groups = vec![TerminalGroup {
        tabs: 1,
        share: 1.0,
        other_dock: false,
        editor: Some(TerminalEditor {
            pane: 0,
            tab: 0,
            active: true,
        }),
    }];
    previous.state.set_session(session.clone());
    let mut next = blank_app(false);
    next.config.terminal_enabled = Some(true);
    next.attach_idle_helper();
    next.state = previous.state.clone();
    next.editor.open_folder(&root).unwrap();
    next.disk.restoring = Some(root.clone());
    next.restore_terminal_for_window();
    let prepared = crate::app::prepare_restore(Some(&root), Some(&session), None);
    *next.disk.prepared.lock().unwrap() = vec![(root, Some(session), prepared)];
    next.poll_prepared_tabs();
    assert!(
        next.editor
            .documents
            .iter()
            .all(|document| !document.terminal)
    );
    assert_eq!(next.editor.documents.len(), 1);
    assert_eq!(next.terminal.tab_count() + next.terminal.want.len(), 1);
    assert!(
        next.terminal
            .groups
            .iter()
            .all(|group| group.editor.is_none() && group.dock == Dock::Primary)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_drag_to_editor_body_edges_or_file_tabs_keeps_the_session_in_bottom() {
    let (mut app, dir, file) = terminal_app("terminal-editor-drag");
    let log = app.attach_recording_helper(&dir);
    let body = app.layout.editor;
    let file_tab = app.hits.tabs[0].tab;
    for to in [
        (body.x + body.w / 2.0, body.y + body.h / 2.0),
        (body.right() - 12.0, body.y + body.h / 2.0),
        (file_tab.x + 4.0, file_tab.y + file_tab.h / 2.0),
    ] {
        let source = panel_tab(&app);
        drag(&mut app, source, to);
        assert_eq!(app.editor.documents.len(), 1);
        assert_eq!(app.editor.active().unwrap().id, file);
        assert!(!app.editor.panes.is_split());
        assert_eq!(app.terminal.tab().unwrap().id, 1);
        assert_eq!(app.terminal.tab().unwrap().rows[0].text, "保留输出");
        assert_eq!(app.terminal.editor_document(), None);
        assert!(app.terminal.primary.open);
    }
    assert!(
        !app.sent_to_helper(&log)
            .iter()
            .any(|message| matches!(message, ToHelper::Spawn { .. } | ToHelper::Close { .. }))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hidden_terminal_page_keeps_messages_without_claiming_visible_frames() {
    let (mut app, dir, file) = terminal_app("terminal-page-hidden");
    app.git.panel.docked = true;
    app.open_log_document("其他功能");
    let blocks = FromHelper::Blocks {
        tab: 1,
        blocks: Vec::new(),
        early: false,
    };
    assert!(!app.terminal.message_is_shown(&blocks));
    app.terminal_message(FromHelper::Event {
        tab: 1,
        event: Event::Title("后台标题".into()),
    });
    assert_eq!(app.terminal.tab().unwrap().title, "后台标题");
    app.activate_bottom(Page::Terminal);
    assert!(app.terminal.message_is_shown(&blocks));
    assert_eq!(app.terminal.tab().unwrap().title, "后台标题");
    assert_eq!(app.focus, Focus::Terminal);
    assert_eq!(app.editor.active().unwrap().id, file);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn closing_one_shell_keeps_the_other_shell_and_source_file() {
    let (mut app, dir, file) = terminal_app("terminal-editor-close");
    let log = app.attach_recording_helper(&dir);
    app.terminal.tabs.push(TermTab::new(2, app.terminal_size()));
    app.move_terminal_to_editor();
    app.close_terminal_tab(0);
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().id, file);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [2]
    );
    assert!(
        app.terminal
            .groups
            .iter()
            .all(|group| group.editor.is_none())
    );
    let closed: Vec<_> = app
        .sent_to_helper(&log)
        .into_iter()
        .filter_map(|message| match message {
            ToHelper::Close { tab } => Some(tab),
            _ => None,
        })
        .collect();
    assert_eq!(closed, [1]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_drop_and_cancelled_terminal_drag_leave_the_session_in_place() {
    let (mut app, dir, file) = terminal_app("terminal-editor-cancel");
    let source = panel_tab(&app);
    let outside = (app.layout.window.right() + 100.0, -40.0);
    drag(&mut app, source, outside);
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    assert!(app.terminal.primary.open);
    let source = panel_tab(&app);
    app.pointer.last_click = None;
    app.on_mouse_move(source.x + 12.0, source.y + source.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    let body = app.layout.editor;
    app.on_mouse_move(body.x + body.w / 2.0, body.bottom() - 2.0);
    assert!(app.terminal_tab_dragged_out());
    app.drop_drags();
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(!app.terminal_tab_dragged_out());
    assert_eq!(app.terminal.editor_document(), None);
    assert_eq!(app.editor.active().unwrap().id, file);
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    assert!(app.terminal.primary.open);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn alt_drag_cannot_duplicate_a_shell_into_an_editor_pane() {
    let (mut app, dir, file) = terminal_app("terminal-editor-alt");
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    let source = panel_tab(&app);
    let body = app.layout.editor;
    drag(
        &mut app,
        source,
        (body.right() - 12.0, body.y + body.h / 2.0),
    );
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.editor.active().unwrap().id, file);
    assert!(!app.editor.panes.is_split());
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [1]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

fn input_region_pixels(app: &App, rect: Rect) -> Vec<u32> {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let left = (rect.x * SCALE).round() as usize;
    let top = (rect.y * SCALE).round() as usize;
    let width = (rect.w * SCALE).round() as usize;
    let height = (rect.h * SCALE).round() as usize;
    let stride = image.width as usize;
    let mut pixels = Vec::with_capacity(width * height);
    for row in top..top + height {
        pixels.extend_from_slice(&image.pixels[row * stride + left..row * stride + left + width]);
    }
    pixels
}

#[test]
fn terminal_composition_is_visible_only_in_the_focused_internal_group() {
    let (mut app, dir, _) = terminal_app("terminal-group-ime-owner");
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(2, size));
    app.move_terminal_to_new_group();
    paint(&mut app);
    let region = |app: &App| {
        let grid = app.terminal_grid();
        Rect::new(grid.x, grid.y, 240.0, app.fonts.terminal_line_height + 2.0)
    };
    let focused_region = region(&app);
    let other_region = app.with_terminal_group(0, |app| region(app));
    let focused_before = input_region_pixels(&app, focused_region);
    let other_before = input_region_pixels(&app, other_region);
    app.on_ime(winit::event::Ime::Preedit("仅当前终端".into(), None));
    paint(&mut app);
    assert_eq!(input_region_pixels(&app, other_region), other_before);
    assert_ne!(input_region_pixels(&app, focused_region), focused_before);
    app.on_ime(winit::event::Ime::Preedit(String::new(), None));
    app.focus_terminal_group(0);
    paint(&mut app);
    let focused_before = input_region_pixels(&app, focused_region);
    let other_before = input_region_pixels(&app, other_region);
    app.on_ime(winit::event::Ime::Preedit("仅另一分栏".into(), None));
    paint(&mut app);
    assert_eq!(input_region_pixels(&app, focused_region), focused_before);
    assert_ne!(input_region_pixels(&app, other_region), other_before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn legacy_new_editor_terminal_command_creates_one_bottom_shell_at_final_size() {
    let dir = sample_folder("terminal-editor-command");
    let mut app = app_with(&dir.join("short.rs"), false);
    let file = app.editor.active().unwrap().id;
    app.config.terminal_enabled = Some(true);
    let log = app.attach_recording_helper(&dir);
    assert!(!app.terminal.primary.open && app.terminal.tab_count() == 0);
    app.run_action(crate::keymap::Action::NewEditorTerminal);
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().id, file);
    assert!(
        app.editor
            .documents
            .iter()
            .all(|document| !document.terminal)
    );
    assert!(app.terminal.primary.open);
    assert_eq!(app.terminal.tab_count(), 1);
    assert_eq!(app.bottom_selected(), Page::Terminal);
    let sent = app.sent_to_helper(&log);
    assert_eq!(
        sent.iter()
            .filter(|message| matches!(message, ToHelper::Spawn { .. }))
            .count(),
        1
    );
    assert!(
        !sent
            .iter()
            .any(|message| matches!(message, ToHelper::Resize { .. }))
    );
    std::fs::remove_dir_all(dir).unwrap();
}
