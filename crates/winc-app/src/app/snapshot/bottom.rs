use super::*;
use crate::app::terminal::{Dock, TermTab};
use crate::app::workspace::bottom::Page;
use winc_config::{BottomSession, BottomTab, TerminalEditor, TerminalGroup, TerminalSession};

fn with_shell() -> App {
    let mut app = blank_app(false);
    app.editor.new_untitled();
    app.config.terminal_enabled = Some(true);
    let size = winc_pty::protocol::Size {
        cols: 80,
        rows: 24,
        width: 640,
        height: 480,
    };
    app.terminal.tabs.push(TermTab::new(41, size));
    app.select_bottom(Page::Terminal, false);
    app
}

#[test]
fn status_panel_buttons_toggle_their_visible_page_without_replacing_state() {
    use crate::app::StatusItem;
    for (item, target) in [
        (StatusItem::Terminal, Page::Terminal),
        (StatusItem::GitPanel, Page::Git),
    ] {
        for selected in [Page::Terminal, Page::Git, Page::Extract] {
            for open in [false, true] {
                for focus in [Focus::Editor, Focus::Terminal, Focus::GitPanel] {
                    let mut app = with_shell();
                    app.git.panel.docked = true;
                    let (id, _) = app.open_log_document("保留日志");
                    app.terminal.height = 360.0;
                    app.select_bottom(selected, false);
                    if !open {
                        app.hide_bottom();
                    }
                    app.focus = focus;
                    app.open_status_menu(item);
                    assert_eq!(
                        app.terminal.primary.open,
                        !(open && selected == target),
                        "{item:?} selected={selected:?} open={open} focus={focus:?}"
                    );
                    if app.terminal.primary.open {
                        assert_eq!(app.bottom_selected(), target);
                    }
                    assert_eq!(app.terminal.height, 360.0);
                    assert_eq!(app.terminal.tabs[0].id, 41);
                    assert_eq!(app.git.panel.docs[0].id, id);
                }
            }
        }
    }
}

#[test]
fn bottom_pages_share_full_width_height_and_maximize_state() {
    let mut app = with_shell();
    let initial = app.layout.editor;
    let card = app.terminal.panels.card;
    assert!(card.x <= app.layout.editor.x);
    assert_eq!(
        card.w,
        app.layout.window.w - 2.0 * crate::theme::ISLAND_MARGIN
    );
    app.git.panel.docked = true;
    let (id, _) = app.open_log_document("共享日志");
    app.relayout();
    assert_eq!(app.bottom_selected(), Page::Git);
    assert_eq!(app.layout.editor, initial);
    assert_eq!(app.terminal.panels.card, card);
    assert_eq!(app.layout.terminal.h, 0.0);
    assert!(!app.terminal.group_shown(0));
    app.toggle_bottom_maximized();
    assert!(app.terminal.primary.maximized);
    let maximum = app.terminal.panels.card;
    app.select_bottom(Page::Terminal, false);
    assert_eq!(app.terminal.panels.card, maximum);
    assert_eq!(app.terminal.tabs[0].id, 41);
    assert!(app.git.panel.docs.iter().any(|doc| doc.id == id));
    app.hide_bottom();
    assert_eq!(app.terminal.tabs.len(), 1);
    assert!(app.terminal.primary.maximized);
}

#[test]
fn disabling_terminal_keeps_git_and_shared_panel_state() {
    let mut app = with_shell();
    app.git.panel.docked = true;
    app.open_log_document("独立日志");
    app.terminal.height = 360.0;
    app.config.terminal_enabled = Some(false);
    app.stop_terminal();
    assert_eq!(app.bottom_selected(), Page::Git);
    assert!(app.terminal.primary.open);
    assert_eq!(app.terminal.height, 360.0);
    assert!(app.git_panel_shown());
    assert!(!app.bottom_pages().contains(&Page::Terminal));
}

#[test]
fn old_right_and_editor_shells_migrate_without_losing_metadata() {
    let mut app = blank_app(false);
    app.config.terminal_enabled = Some(true);
    app.config.terminal_right = Some(true);
    let session = TerminalSession {
        tabs: vec!["/tmp/第一".into(), "/tmp/第二".into(), "/tmp/第三".into()],
        names: vec!["右侧".into(), "编辑区".into(), "下方".into()],
        outputs: vec!["a".into(), "b".into(), "c".into()],
        active: 1,
        groups: vec![
            TerminalGroup {
                tabs: 1,
                share: 1.0,
                other_dock: false,
                editor: None,
            },
            TerminalGroup {
                tabs: 1,
                share: 2.0,
                other_dock: false,
                editor: Some(TerminalEditor {
                    pane: 0,
                    tab: 0,
                    active: true,
                }),
            },
            TerminalGroup {
                tabs: 1,
                share: 3.0,
                other_dock: true,
                editor: None,
            },
        ],
        height: 330.0,
        right: Some(true),
        ..Default::default()
    };
    app.restore_terminal(&session);
    assert_eq!(app.terminal.groups.len(), 3);
    assert!(
        app.terminal
            .groups
            .iter()
            .all(|group| group.editor.is_none() && group.dock == Dock::Primary)
    );
    assert!(app.editor.documents.iter().all(|doc| !doc.terminal));
    assert_eq!(app.terminal.height, 330.0);
    let restored = app.terminal_session_with_tabs(&[]).unwrap();
    assert_eq!(restored.names, session.names);
    assert_eq!(restored.tabs, session.tabs);
    assert_eq!(restored.active, 1);
    assert_eq!(
        restored
            .groups
            .iter()
            .map(|group| group.share)
            .collect::<Vec<_>>(),
        [1.0, 2.0, 3.0]
    );
}

#[test]
fn restoring_editor_shells_removes_only_empty_terminal_panes() {
    use winc_config::{PaneNode, Session, SessionPane, SessionPanes};
    use winc_editor::panes::PaneId;
    let mut editor = Editor::default();
    let ids: Vec<_> = ["/a.rs", "/b.rs", "/c.rs"]
        .into_iter()
        .map(|path| {
            let index = editor.open_pending(Path::new(path));
            editor.documents[index].id
        })
        .collect();
    let session = Session {
        panes: Some(SessionPanes {
            tree: PaneNode::Split {
                column: false,
                share: 0.5,
                first: Box::new(PaneNode::Pane(0)),
                second: Box::new(PaneNode::Split {
                    column: false,
                    share: 0.5,
                    first: Box::new(PaneNode::Pane(1)),
                    second: Box::new(PaneNode::Pane(2)),
                }),
            },
            panes: vec![
                SessionPane {
                    tabs: vec![0, 1],
                    active: Some(1),
                },
                SessionPane::default(),
                SessionPane {
                    tabs: vec![2],
                    active: Some(2),
                },
            ],
            focused: 1,
            expanded: false,
        }),
        terminal: Some(TerminalSession {
            tabs: vec!["/tmp".into()],
            groups: vec![TerminalGroup {
                tabs: 1,
                share: 1.0,
                other_dock: false,
                editor: Some(TerminalEditor {
                    pane: 1,
                    tab: 0,
                    active: true,
                }),
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    let opened: Vec<_> = ids.iter().copied().map(Some).collect();
    let markers =
        crate::app::lifecycle::backup::restore_session_panes(&mut editor, &session, &opened, &[]);
    assert_eq!(markers, [None]);
    assert_eq!(editor.panes.tree.panes().len(), 2);
    assert_eq!(editor.pane_tabs(PaneId(0)).0, ids[..2]);
    assert_eq!(editor.pane_tabs(PaneId(2)).0, ids[2..]);
    assert!(editor.documents.iter().all(|document| !document.terminal));
}

#[test]
fn new_bottom_layout_wins_and_missing_pages_fall_back_to_saved_content() {
    let mut app = with_shell();
    let session = winc_config::Session {
        bottom: Some(BottomSession {
            open: false,
            height: 380.0,
            maximized: true,
            selected: BottomTab::Extract,
        }),
        ..Default::default()
    };
    app.restore_bottom_session(Some(&session));
    assert_eq!(app.bottom_selected(), Page::Terminal);
    assert_eq!(app.terminal.height, 380.0);
    assert!(!app.terminal.primary.open);
    assert!(app.terminal.primary.maximized);
    let saved = app.bottom_session();
    assert_eq!(saved.selected, BottomTab::Terminal);
}
