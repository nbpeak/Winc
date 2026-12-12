use super::*;
use crate::app::editor::extract::TextView;
use crate::app::terminal::TermTab;
use crate::app::workspace::bottom::Page;
use crate::keymap::Action;
use winit::keyboard::{Key, NamedKey};

fn output(rules: ExtractRules) -> App {
    let mut app = source();
    app.config.extract = Some(ExtractRules {
        output_panel: true,
        ..rules
    });
    app.start_extract();
    finish(&mut app);
    paint(&mut app);
    app
}

#[test]
fn every_mode_shows_complete_output_without_enabling_terminal_or_taking_find_focus() {
    for (mode, expected) in [
        (
            ExtractMode::LocatedLines,
            "untitled:2:  id=A id=A\nuntitled:4:id=B\nuntitled:7:id=A\n",
        ),
        (ExtractMode::FileName, "untitled\n"),
        (ExtractMode::Lines, "  id=A id=A\nid=B\nid=A\n"),
        (ExtractMode::Matches, "id=A\nid=A\nid=B\nid=A\n"),
    ] {
        let mut app = output(ExtractRules {
            mode,
            ..Default::default()
        });
        if mode == ExtractMode::LocatedLines {
            shoot_if_asked(&mut app, "离屏-共享底部提取结果");
        }
        assert_eq!(app.focus, Focus::Search);
        assert!(!app.terminal_enabled());
        assert!(app.bottom_shown(Page::Extract));
        assert_eq!(app.editor.documents.len(), 1);
        let completed = app.bars.extract.last.as_ref().unwrap();
        assert_eq!(completed.result.text, expected);
        assert_eq!(completed.view.text.to_string(), expected);
        assert!(!completed.view.visible.is_empty());
    }
}

#[test]
fn mouse_selection_and_copy_actions_use_output_and_cannot_edit_the_source() {
    let mut app = output(ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    });
    let source = app
        .editor
        .active()
        .unwrap()
        .text()
        .substring(0, app.editor.active().unwrap().text().end_pos());
    let row = &app.bars.extract.last.as_ref().unwrap().view.visible[0];
    let (start, end, y) = (
        row.stops[0].1 + 0.1,
        row.stops[4].1 + 0.1,
        row.rect.y + row.rect.h / 2.0,
    );
    app.on_mouse_move(start, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(end, y);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.focus, Focus::ExtractOutput);
    assert!(app.run_action(Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("id=A"));
    for action in [Action::Cut, Action::Paste, Action::Undo, Action::Redo] {
        assert!(!app.run_action(action));
    }
    let document = app.editor.active().unwrap();
    assert_eq!(
        document.text().substring(0, document.text().end_pos()),
        source
    );
    assert!(app.run_action(Action::SelectAll));
    assert!(app.run_action(Action::Copy));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("id=A\nid=A\nid=B\nid=A\n")
    );
    app.on_mouse_down(MouseButton::Right);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        crate::app::input::context_menu::MenuTarget::Extract(3)
    );
}

#[test]
fn output_origin_jump_restores_editor_space_and_refuses_stale_positions() {
    let mut app = output(ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    });
    let completed = app.bars.extract.last.as_mut().unwrap();
    let source = completed.source;
    let origin = completed.result.origins[2].clone();
    completed.view.select(origin.output, false);
    app.activate_bottom(Page::Extract);
    app.toggle_bottom_maximized();
    app.extract_output_key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(app.editor.active().unwrap().id, source);
    assert_eq!(app.editor.active().unwrap().selection.head, origin.source);
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.terminal.primary.maximized);
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Insert("修改".into()), 1, 4);
    let selection = app.editor.active().unwrap().selection;
    app.focus = Focus::ExtractOutput;
    assert!(app.extract_output_stale());
    app.run_extract_output(23);
    assert_eq!(app.editor.active().unwrap().selection, selection);
    assert_eq!(app.focus, Focus::ExtractOutput);
    assert!(!app.extract_output_enabled(23));
    assert!(app.status_text().unwrap().contains("来源"));
    app.editor.close(0);
    assert!(app.extract_output_stale());
    app.run_extract_output(21);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("id=A\nid=A\nid=B\nid=A\n")
    );
}

#[test]
fn selecting_a_whole_output_line_jumps_to_that_line_instead_of_the_next_record() {
    let mut app = output(ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    });
    let completed = app.bars.extract.last.as_mut().unwrap();
    let first = completed.result.origins[0].source;
    completed.view.select_line();
    assert_eq!(completed.view.selection(), 0..5);
    assert_eq!(app.extract_output_origin(), Some(first));
    app.run_extract_output(23);
    assert_eq!(app.editor.active().unwrap().selection.head, first);
}

#[test]
fn csv_headers_and_context_separators_have_no_source_destination() {
    let mut app = output(ExtractRules {
        mode: ExtractMode::Lines,
        before: 1,
        ..Default::default()
    });
    let completed = app.bars.extract.last.as_mut().unwrap();
    let index = completed.result.text.find("----").unwrap();
    let at = completed.result.text[..index].chars().count();
    completed.view.select(at, false);
    assert_eq!(app.extract_output_origin(), None);
    let mut app = output(ExtractRules {
        statistics: true,
        ..Default::default()
    });
    assert_eq!(app.extract_output_origin(), None);
    let completed = app.bars.extract.last.as_mut().unwrap();
    let origin = completed.result.origins[0].clone();
    completed.view.select(origin.output, false);
    assert_eq!(app.extract_output_origin(), Some(origin.source));
    app.run_extract_output(23);
    assert_eq!(app.editor.active().unwrap().selection.head, origin.source);
}

#[test]
fn closing_output_cancels_its_job_and_late_completion_never_reopens_it() {
    let mut app = output(ExtractRules::default());
    app.start_extract();
    let cancelled = app.bars.extract.job.as_ref().unwrap().cancelled.clone();
    app.close_extract_output();
    assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
    assert!(app.bars.extract.job.is_none());
    for _ in 0..100 {
        app.extract_tick(Instant::now());
        std::thread::yield_now();
    }
    assert!(app.bars.extract.last.is_none());
    assert!(!app.bottom_pages().contains(&Page::Extract));
    assert!(!app.terminal.primary.open);
}

#[test]
fn closing_an_old_output_does_not_cancel_a_job_destined_for_a_new_document() {
    let mut app = output(ExtractRules::default());
    app.config.extract.as_mut().unwrap().output_panel = false;
    app.start_extract();
    app.close_extract_output();
    assert!(app.bars.extract.job.is_some());
    finish(&mut app);
    assert_eq!(app.editor.documents.len(), 2);
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(app.bars.extract.last.is_none());
    assert!(!app.bottom_pages().contains(&Page::Extract));
}

#[test]
fn opening_result_as_a_document_keeps_the_output_and_creates_an_editable_dirty_copy() {
    let mut app = output(ExtractRules {
        statistics: true,
        csv: winc_config::ExtractCsv::Semicolon,
        ..Default::default()
    });
    let text = app.bars.extract.last.as_ref().unwrap().result.text.clone();
    app.activate_bottom(Page::Extract);
    app.toggle_bottom_maximized();
    app.run_extract_output(22);
    let document = app.editor.active().unwrap();
    assert!(document.is_dirty() && !document.readonly);
    assert_eq!(
        document.text().substring(0, document.text().end_pos()),
        text
    );
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.terminal.primary.maximized);
    assert_eq!(app.bars.extract.last.as_ref().unwrap().result.text, text);
    app.run(Command::Insert("可编辑".into()));
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .substring(0, 3)
            .starts_with("可编辑")
    );
    assert_eq!(app.bars.extract.last.as_ref().unwrap().result.text, text);
}

#[test]
fn terminal_git_and_output_share_geometry_and_keep_their_page_state() {
    let mut app = output(ExtractRules::default());
    app.config.terminal_enabled = Some(true);
    app.terminal.tabs.push(TermTab::new(
        71,
        winc_pty::protocol::Size {
            cols: 80,
            rows: 24,
            width: 640,
            height: 480,
        },
    ));
    app.bars.extract.last.as_mut().unwrap().view.select(5, true);
    let card = app.terminal.panels.card;
    app.activate_bottom(Page::Terminal);
    assert_eq!(app.terminal.panels.card, card);
    app.git.panel.docked = true;
    let (git, _) = app.open_log_document("保留日志");
    assert_eq!(app.terminal.panels.card, card);
    app.activate_bottom(Page::Extract);
    assert_eq!(app.terminal.panels.card, card);
    assert_eq!(
        app.bars.extract.last.as_ref().unwrap().view.selection(),
        0..5
    );
    assert_eq!(app.terminal.tabs[0].id, 71);
    assert!(app.git.panel.docs.iter().any(|document| document.id == git));
    app.config.terminal_enabled = Some(false);
    app.stop_terminal();
    assert!(app.bottom_shown(Page::Extract));
    assert_eq!(app.terminal.panels.card, card);
    app.run_extract_output(21);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some(app.bars.extract.last.as_ref().unwrap().result.text.as_str())
    );
}

#[test]
fn long_lines_are_fully_reachable_and_copyable_with_bounded_draw_work() {
    let mut app = source();
    let text = format!("{}命中{}", "前".repeat(15000), "后".repeat(5000));
    app.editor.active_mut().unwrap().selection = winc_core::Selection {
        anchor: 0,
        head: app.editor.active().unwrap().text().end_pos(),
    };
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Insert(text.clone()), 1, 4);
    app.bars.find.input.set_text("命中");
    app.search_changed();
    app.config.extract = Some(ExtractRules {
        output_panel: true,
        mode: ExtractMode::Lines,
        ..Default::default()
    });
    app.start_extract();
    finish(&mut app);
    app.activate_bottom(Page::Extract);
    paint(&mut app);
    let view = &app.bars.extract.last.as_ref().unwrap().view;
    assert!(view.rows > 10);
    assert!(view.visible.iter().all(|row| row.range.len() <= 1024));
    app.extract_output_key(&Key::Named(NamedKey::End), false, true);
    app.extract_output_key(&Key::Named(NamedKey::Home), true, true);
    app.run_action(Action::Copy);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some(format!("{text}\n").as_str())
    );
}

#[test]
fn sparse_long_line_index_keeps_short_lines_and_unicode_positions_exact() {
    let text = format!("甲\r\n{}\n乙\n{}\n", "中".repeat(2049), "文".repeat(1025));
    let view = TextView::new(&text);
    assert_eq!(view.rows, 8);
    let rows: Vec<_> = (0..view.rows)
        .map(|row| view.text.slice(view.range(row)).to_string())
        .collect();
    assert_eq!(
        rows,
        [
            "甲".into(),
            "中".repeat(1024),
            "中".repeat(1024),
            "中".into(),
            "乙".into(),
            "文".repeat(1024),
            "文".into(),
            String::new()
        ]
    );
    for row in 0..view.rows {
        assert_eq!(view.row_of(view.range(row).start), row);
    }
}

#[test]
fn statistics_respect_all_csv_formats_in_both_destinations() {
    for (csv, delimiter) in [
        (winc_config::ExtractCsv::Comma, ','),
        (winc_config::ExtractCsv::Tab, '\t'),
        (winc_config::ExtractCsv::Semicolon, ';'),
    ] {
        let expected = format!("字符串{delimiter}次数\nid=A{delimiter}3\nid=B{delimiter}1\n");
        for output_panel in [false, true] {
            let mut app = source();
            app.config.extract = Some(ExtractRules {
                statistics: true,
                csv,
                output_panel,
                ..Default::default()
            });
            app.start_extract();
            finish(&mut app);
            let actual = if output_panel {
                app.bars.extract.last.as_ref().unwrap().result.text.clone()
            } else {
                let doc = app.editor.active().unwrap();
                assert!(doc.is_dirty() && !doc.readonly);
                doc.text().substring(0, doc.text().end_pos())
            };
            assert_eq!(actual, expected);
        }
    }
}

#[test]
fn narrow_header_menu_reaches_every_page_and_preserves_the_live_shell() {
    use crate::app::workspace::bottom::Hit;
    let mut app = output(ExtractRules::default());
    app.config.terminal_enabled = Some(true);
    app.terminal.tabs.push(TermTab::new(
        71,
        winc_pty::protocol::Size {
            cols: 80,
            rows: 24,
            width: 640,
            height: 480,
        },
    ));
    app.git.panel.docked = true;
    app.open_log_document("窄窗口日志");
    app.activate_bottom(Page::Extract);
    app.frame.renderer = Some(offscreen(&app, (260.0, 500.0), SCALE));
    app.relayout();
    paint(&mut app);
    let card = app.terminal.panels.card;
    let more = app
        .terminal
        .panels
        .hits
        .iter()
        .find(|(_, hit)| *hit == Hit::Pages)
        .unwrap()
        .0;
    app.on_mouse_move(more.x + more.w / 2.0, more.y + more.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        crate::app::input::context_menu::MenuTarget::BottomPages
    );
    for page in [Page::Git, Page::Terminal, Page::Extract] {
        if app.overlays.context_menu.is_none() {
            app.press_bottom(Hit::Pages);
        }
        app.run_menu_command(MenuCommand::BottomPage(page));
        assert_eq!(app.bottom_selected(), page);
        assert_eq!(app.terminal.panels.card, card);
        assert_eq!(app.terminal.tabs[0].id, 71);
    }
}

#[test]
fn dragging_shared_bottom_divider_tracks_the_pointer_on_every_page() {
    let mut app = output(ExtractRules::default());
    app.config.terminal_enabled = Some(true);
    app.terminal.tabs.push(TermTab::new(
        71,
        winc_pty::protocol::Size {
            cols: 80,
            rows: 24,
            width: 640,
            height: 480,
        },
    ));
    app.git.panel.docked = true;
    app.open_log_document("共享拖拽日志");
    for page in [Page::Extract, Page::Git, Page::Terminal] {
        app.select_bottom(page, false);
        app.terminal.height = 300.0;
        app.relayout();
        let card = app.terminal.panels.card;
        let divider = app.terminal.panels.divider;
        let (x, y) = (divider.x + divider.w / 2.0, divider.y + divider.h / 2.0);
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_move(x, y - 60.0);
        assert_eq!(app.terminal.panels.card.h, card.h + 60.0);
        assert_eq!(app.terminal.panels.card.y, card.y - 60.0);
        assert_eq!(app.terminal.height, app.terminal.panels.card.h);
        app.on_mouse_move(x, y + 25.0);
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(app.terminal.panels.card.h, card.h - 25.0);
        assert_eq!(app.terminal.panels.card.y, card.y + 25.0);
        assert_eq!(app.bottom_selected(), page);
        assert_eq!(app.terminal.tabs[0].id, 71);
        let divider = app.terminal.panels.divider;
        app.on_mouse_move(divider.x + divider.w / 2.0, divider.y + divider.h / 2.0);
        for _ in 0..2 {
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
        }
        assert_eq!(
            app.terminal.panels.card.h,
            crate::app::workspace::bottom::DEFAULT_HEIGHT
        );
        assert_eq!(app.bottom_selected(), page);
        assert_eq!(app.terminal.tabs[0].id, 71);
    }
}

#[test]
fn shared_auxiliary_headers_still_support_context_menus_and_dragging_to_the_right() {
    use crate::app::workspace::bottom::Hit;
    let mut app = output(ExtractRules::default());
    app.set_outline_position(winc_config::OutlinePosition::Right);
    app.dock_search_results();
    paint(&mut app);
    let hit = Hit::Page(Page::Aux(crate::app::AuxTab::Result(None)));
    let tab = app
        .terminal
        .panels
        .hits
        .iter()
        .find(|(_, candidate)| *candidate == hit)
        .unwrap()
        .0;
    let start = (tab.x + 8.0, tab.y + tab.h / 2.0);
    app.on_mouse_move(start.0, start.1);
    app.on_mouse_down(MouseButton::Right);
    assert_eq!(
        app.overlays.context_menu.as_ref().unwrap().target,
        crate::app::input::context_menu::MenuTarget::AuxTab(crate::app::AuxTab::Result(None))
    );
    app.overlays.context_menu = None;
    app.on_mouse_down(MouseButton::Left);
    let right = app.layout.other_terminal;
    app.on_mouse_move(right.x + right.w / 2.0, right.y + right.h / 2.0);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.result_tab_right(None));
    assert!(app.bottom_shown(Page::Extract));
    assert!(app.bars.extract.last.is_some());
}

#[test]
fn output_toolbar_remains_inside_a_narrow_shared_panel() {
    let mut app = output(ExtractRules::default());
    for width in [260.0, 340.0] {
        app.frame.renderer = Some(offscreen(&app, (width, 500.0), SCALE));
        app.relayout();
        let search = app.search_parts();
        assert!(search.field.w >= 100.0);
        assert!(search.case_toggle.y >= search.field.bottom());
        assert!(search.extract.y >= search.case_toggle.y);
        assert!(search.extract_arrow.bottom() <= app.layout.search.bottom());
        shoot_if_asked(&mut app, &format!("离屏-提取输出-{width}"));
        let parts = app.extract_output_parts();
        for (button, choice) in parts.buttons {
            assert!(button.x >= 0.0 && button.right() <= width);
            assert!(
                app.extract_output_hit(button.x + 2.0, button.y + 2.0)
                    .is_some()
            );
            if choice == 21 {
                app.on_mouse_move(button.x + 2.0, button.y + 2.0);
                app.on_mouse_down(MouseButton::Left);
                app.on_mouse_up(MouseButton::Left);
            }
        }
        assert_eq!(
            app.clipboard.copied.as_deref(),
            Some(app.bars.extract.last.as_ref().unwrap().result.text.as_str())
        );
    }
}
