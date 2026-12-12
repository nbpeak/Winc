use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::terminal::{Dock, HeaderHit};
use crate::app::workspace::bottom::{Hit, Page};
use crate::keymap::Action;
use winc_config::{BottomSession, BottomTab, Session, State, TerminalGroup, TerminalSession};
use winc_pty::protocol::ToHelper;

fn two_groups(app: &mut App) {
    show_terminal(app, "$ cargo run\r\n监听中\r\n");
    add_tab(app, "sh", "$ assistant\r\n等待输入\r\n> ");
    app.terminal.tabs[0].name = "开发服务".into();
    app.terminal.tabs[1].name = "助手".into();
    app.move_terminal_to_new_group();
    paint(app);
}

fn click_at(app: &mut App, rect: Rect) {
    app.pointer.last_click = None;
    app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
}

fn show_git(app: &mut App) {
    app.git.panel.docked = true;
    app.open_log_document("测试日志");
    app.select_bottom(Page::Git, true);
}

#[test]
fn legacy_position_actions_keep_live_shells_in_bottom_without_spawn_or_close() {
    let dir = sample_folder("bottom-legacy-actions");
    let mut app = app_with(&dir.join("short.rs"), false);
    two_groups(&mut app);
    let log = app.attach_recording_helper(&dir);
    let ids: Vec<_> = app.terminal.all_tabs().map(|tab| tab.id).collect();
    for action in [
        Action::MoveTerminalToOtherDock,
        Action::MoveTerminalToEditor,
        Action::MoveTerminalToPanel,
        Action::ToggleTerminalPosition,
    ] {
        assert!(app.run_action(action));
        assert!(
            app.terminal
                .groups
                .iter()
                .all(|group| group.dock == Dock::Primary && group.editor.is_none())
        );
        assert_eq!(
            app.terminal
                .all_tabs()
                .map(|tab| tab.id)
                .collect::<Vec<_>>(),
            ids
        );
        assert_eq!(app.layout.other_terminal, Rect::default());
    }
    assert!(
        app.sent_to_helper(&log)
            .iter()
            .all(|message| !matches!(message, ToHelper::Spawn { .. } | ToHelper::Close { .. }))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn closing_last_shell_selects_an_existing_git_page_without_creating_a_shell() {
    let dir = sample_folder("bottom-close-last-shell");
    let mut app = app_with(&dir.join("short.rs"), false);
    show_terminal(&mut app, "$ ");
    app.attach_idle_helper();
    show_git(&mut app);
    app.activate_bottom(Page::Terminal);
    app.close_terminal_tab(0);
    assert!(app.terminal.tabs.is_empty() && app.terminal.want.is_empty());
    assert!(app.git_panel_shown());
    assert_eq!(app.focus, Focus::GitPanel);
    assert!(!app.terminal_connected());
    app.close_panel_log(0);
    assert!(!app.terminal.primary.open);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shared_header_hides_and_restores_the_last_page_and_focus() {
    let mut app = blank_app(false);
    two_groups(&mut app);
    show_git(&mut app);
    paint(&mut app);
    let hide = app
        .terminal
        .panels
        .hits
        .iter()
        .find(|(_, hit)| *hit == Hit::Hide)
        .unwrap()
        .0;
    click_at(&mut app, hide);
    assert!(!app.terminal.primary.open);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.terminal.tab_count(), 2);
    assert!(app.run_action(Action::ToggleTerminalPanel));
    assert!(app.git_panel_shown());
    assert_eq!(app.focus, Focus::GitPanel);
    assert!(app.run_action(Action::MaximizeTerminal));
    let maximized = app.terminal.panels.card;
    app.activate_bottom(Page::Terminal);
    assert_eq!(app.terminal.panels.card, maximized);
    assert!(app.terminal.primary.maximized);
    app.run_action(Action::MaximizeTerminal);
    assert!(!app.terminal.primary.maximized);
}

#[test]
fn shared_session_keeps_shell_groups_and_one_geometry_record() {
    let dir = sample_folder("bottom-session-groups");
    let mut app = app_with(&dir.join("short.rs"), false);
    two_groups(&mut app);
    app.terminal.height = 291.0;
    app.hide_bottom();
    let mut state = State::default();
    state.set_session(Session {
        folder: dir.clone(),
        terminal: app.terminal_session_with_tabs(&[]),
        bottom: Some(app.bottom_session()),
        ..Default::default()
    });
    let json = state.to_json();
    assert_eq!(json.matches("\"height\"").count(), 1);
    let state = State::parse(&json);
    let session = state.session_for(&dir).unwrap();
    app.close_all_terminal_tabs();
    app.restore_terminal(session.terminal.as_ref().unwrap());
    app.restore_bottom_session(Some(session));
    app.attach_idle_helper();
    assert!(!app.terminal.primary.open);
    assert_eq!(app.terminal.height, 291.0);
    app.activate_bottom(Page::Terminal);
    app.relayout();
    assert_eq!(app.terminal.tab_count(), 2);
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.name.as_str())
            .collect::<Vec<_>>(),
        ["开发服务", "助手"]
    );
    assert!(
        app.terminal
            .groups
            .iter()
            .all(|group| group.dock == Dock::Primary)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn old_right_only_layout_uses_default_bottom_height_and_keeps_the_shell() {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    let session = TerminalSession {
        tabs: vec!["/tmp".into()],
        names: vec!["右侧旧会话".into()],
        open: false,
        other_open: true,
        height: 270.0,
        width: 430.0,
        right: Some(false),
        groups: vec![TerminalGroup {
            tabs: 1,
            share: 1.0,
            other_dock: true,
            editor: None,
        }],
        ..Default::default()
    };
    app.restore_terminal(&session);
    assert!(app.terminal.primary.open);
    assert!(!app.terminal.other.open);
    assert_eq!(
        app.terminal.height,
        crate::app::workspace::bottom::DEFAULT_HEIGHT
    );
    app.attach_idle_helper();
    app.relayout();
    assert_eq!(app.terminal.tab_count(), 1);
    assert_eq!(app.terminal.tab().unwrap().name, "右侧旧会话");
    assert_eq!(app.terminal.group_dock(0), Dock::Primary);
}

#[test]
fn fixed_position_settings_and_menus_offer_no_right_or_editor_destination() {
    let mut app = blank_app(false);
    two_groups(&mut app);
    let card = app.terminal.panels.card;
    app.set_terminal_position(true);
    assert_eq!(app.terminal.panels.card, card);
    assert!(!app.terminal_right());
    let mut config = app.config.clone();
    config.terminal_right = Some(true);
    app.adopt_config(config);
    assert_eq!(app.terminal.panels.card, card);
    paint(&mut app);
    assert!(!app.hits.terminal.iter().any(|(_, hit)| matches!(
        hit,
        HeaderHit::Position | HeaderHit::Hide | HeaderHit::Maximize
    )));
    let choices = crate::app::input::context_menu::terminal_position_menu();
    assert_eq!(
        choices,
        vec![MenuEntry::Item(MenuCommand::TerminalPosition(false), false)]
    );
}

#[test]
fn hidden_terminal_page_receives_no_credit_and_reopening_keeps_every_group() {
    let dir = sample_folder("bottom-hidden-credit");
    let mut app = app_with(&dir.join("short.rs"), false);
    two_groups(&mut app);
    let log = app.attach_recording_helper(&dir);
    show_git(&mut app);
    for group in 0..app.terminal.group_count() {
        app.with_terminal_group(group, |app| {
            app.terminal.tab_mut().unwrap().credit_due = true
        });
    }
    let before = app.sent_to_helper(&log).len();
    app.after_terminal_frame();
    assert!(
        !app.sent_to_helper(&log)[before..]
            .iter()
            .any(|message| matches!(message, ToHelper::Credit { .. }))
    );
    app.activate_bottom(Page::Terminal);
    app.after_terminal_frame();
    let sent = app.sent_to_helper(&log);
    let mut credits: Vec<_> = sent[before..]
        .iter()
        .filter_map(|message| match message {
            ToHelper::Credit { tab } => Some(*tab),
            _ => None,
        })
        .collect();
    credits.sort();
    credits.dedup();
    assert_eq!(credits, [1, 2]);
    assert!(
        sent[before..]
            .iter()
            .all(|message| !matches!(message, ToHelper::Close { .. } | ToHelper::Spawn { .. }))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn search_results_and_right_outline_use_fixed_sides_while_bottom_maximizes() {
    let mut app = blank_app(false);
    two_groups(&mut app);
    app.dock_search_results();
    assert_eq!(
        app.bottom_selected(),
        Page::Aux(crate::app::AuxTab::Result(None))
    );
    app.set_outline_position(winc_config::OutlinePosition::Right);
    assert!(app.terminal.other.open);
    app.show_result_tab(None);
    app.run_action(Action::MaximizeTerminal);
    paint(&mut app);
    assert!(app.docked_search_shown());
    assert_eq!(app.focus, Focus::SearchDock);
    assert_eq!(app.layout.other_terminal, Rect::default());
    app.activate_bottom(Page::Terminal);
    assert!(app.terminal.primary.maximized);
    app.show_result_tab(None);
    assert!(app.docked_search_shown());
    app.run_action(Action::MaximizeTerminal);
    assert!(app.layout.other_terminal.w > 0.0);
}

#[test]
fn unavailable_saved_page_does_not_launch_a_new_shell() {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    let session = Session {
        bottom: Some(BottomSession {
            open: true,
            selected: BottomTab::Extract,
            ..Default::default()
        }),
        ..Default::default()
    };
    app.restore_bottom_session(Some(&session));
    assert!(!app.terminal.primary.open);
    assert!(app.terminal.want.is_empty());
    assert!(!app.terminal_connected());
}
