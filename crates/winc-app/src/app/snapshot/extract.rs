mod output;

use super::*;
use crate::app::editor::extract::{Draft, Part};
use crate::layout::SearchButton;
use winc_config::{ExtractMode, ExtractRules};
use winc_core::Lines;

fn source() -> App {
    let mut app = blank_app(false);
    app.editor.new_untitled();
    app.editor.active_mut().unwrap().execute(
        Command::Insert("开始\n  id=A id=A\n中间\nid=B\n结束\n无关\nid=A".into()),
        10,
        4,
    );
    app.open_find(false, false);
    app.edit_field(|field| field.insert("id=[A-Z]"));
    app.bars.search.regex = true;
    app.search_changed();
    paint(&mut app);
    app
}

fn finish(app: &mut App) {
    let end = Instant::now() + Duration::from_secs(10);
    while app.bars.extract.job.is_some() && Instant::now() < end {
        app.extract_tick(Instant::now());
        std::thread::yield_now();
    }
    assert!(app.bars.extract.job.is_none(), "提取任务未及时结束");
}

#[test]
fn native_edit_commands_stay_inside_the_extract_options_draft() {
    use crate::keymap::Action;
    let mut app = source();
    let original = app.editor.active().unwrap().selection;
    let revision = app.editor.active().unwrap().revision;
    app.extract_command(MenuCommand::Extract(0));
    app.activate_extract_part(Part::Before);
    #[cfg(target_os = "macos")]
    {
        let tag = app
            .command_menus()
            .into_iter()
            .flat_map(|menu| menu.items.into_iter().flatten())
            .find(|item| item.title == Action::SelectAll.title())
            .unwrap()
            .tag;
        app.run_command_menu(tag);
    }
    #[cfg(not(target_os = "macos"))]
    app.run_action(Action::SelectAll);
    assert_eq!(app.focus, Focus::Dialog);
    assert_eq!(
        app.bars.extract.draft.as_ref().unwrap().fields[0].selection(),
        (0, 1)
    );
    app.on_ime(winit::event::Ime::Commit("1".into()));
    assert_eq!(
        app.bars.extract.draft.as_ref().unwrap().fields[0].text(),
        "1"
    );
    app.run_action(Action::SelectAll);
    app.run_action(Action::Copy);
    assert_eq!(app.clipboard.copied.as_deref(), Some("1"));
    app.run_action(Action::NewFile);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.editor.active().unwrap().selection, original);
    assert_eq!(app.editor.active().unwrap().revision, revision);
    app.run_action(Action::CloseTab);
    assert!(app.bars.extract.draft.is_none());
    assert_eq!(app.editor.documents.len(), 1);
}

#[test]
fn extract_toolbar_wraps_by_label_width_and_keeps_every_hit_inside() {
    use crate::layout::SearchParts;
    let buttons = [
        SearchButton::Expand,
        SearchButton::Case,
        SearchButton::Word,
        SearchButton::Regex,
        SearchButton::Prev,
        SearchButton::Next,
        SearchButton::Filter,
        SearchButton::Extract,
        SearchButton::ExtractArrow,
        SearchButton::Close,
    ];
    for label_width in [38.0, 54.0, 110.0] {
        for width in [488.0, 470.0, 340.0, 260.0, 180.0, 120.0] {
            for replacing in [false, true] {
                let bar = Rect::new(10.0, 20.0, width, 0.0);
                let parts = SearchParts::new(bar, label_width, replacing, false);
                for button in buttons {
                    let rect = parts.rect(button);
                    assert!(rect.x >= bar.x && rect.right() <= bar.right());
                    assert!(rect.y >= bar.y && rect.bottom() <= bar.y + parts.height);
                    assert_eq!(
                        parts.button_at(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
                        Some(button)
                    );
                }
                assert_eq!(parts.expand.y, parts.close.y);
                if parts.extract.y == parts.expand.y {
                    assert!(parts.field.w >= 160.0);
                    assert!(parts.filter.right() <= parts.extract.x);
                    assert!(parts.extract_arrow.right() <= parts.close.x);
                    assert_eq!(parts.height, if replacing { 72.0 } else { 36.0 });
                } else {
                    assert_eq!(parts.case_toggle.y, parts.expand.y + 36.0);
                }
                if replacing {
                    assert!(parts.replace_field.y >= parts.extract.bottom());
                }
                assert_eq!(parts.status.h, 0.0);
                let busy = SearchParts::new(bar, label_width, replacing, true);
                assert_eq!(busy.height, parts.height + 24.0);
                assert_eq!(busy.extract, parts.extract);
            }
        }
    }
    let bar = Rect::new(0.0, 0.0, 488.0, 0.0);
    assert_eq!(SearchParts::new(bar, 38.0, false, false).height, 36.0);
    assert_eq!(SearchParts::new(bar, 110.0, false, false).height, 72.0);
}

#[test]
fn extract_main_action_and_arrow_are_separate_at_narrow_width() {
    let mut app = source();
    for width in [488.0, 340.0, 260.0] {
        app.layout.search.w = width;
        let parts = app.search_parts();
        assert_eq!(
            parts.button_at(parts.extract.x + 4.0, parts.extract.y + 4.0),
            Some(SearchButton::Extract)
        );
        assert_eq!(
            parts.button_at(parts.extract_arrow.x + 4.0, parts.extract_arrow.y + 4.0),
            Some(SearchButton::ExtractArrow)
        );
    }
    let before = app.editor.documents.len();
    app.press_search_button(SearchButton::ExtractArrow);
    assert!(app.overlays.context_menu.is_some());
    assert!(app.bars.extract.job.is_none());
    assert!(app.bars.extract.draft.is_none());
    app.run_menu_command(MenuCommand::Extract(0));
    assert!(app.bars.extract.draft.is_some());
    app.close_extract_options();
    app.press_search_button(SearchButton::Extract);
    assert!(app.bars.extract.job.is_some());
    finish(&mut app);
    assert_eq!(app.editor.documents.len(), before + 1);
    let doc = app.editor.active().unwrap();
    assert!(doc.is_dirty());
    assert!(!doc.readonly);
    assert_eq!(
        doc.text().substring(0, doc.text().end_pos()),
        "untitled:2:  id=A id=A\nuntitled:4:id=B\nuntitled:7:id=A\n"
    );
}

#[test]
fn extract_cancel_reset_and_confirm_preserve_saved_rules() {
    let mut app = source();
    let rules = ExtractRules {
        mode: ExtractMode::Matches,
        before: 7,
        statistics: true,
        ..Default::default()
    };
    app.config.extract = Some(rules.clone());
    app.extract_command(MenuCommand::Extract(0));
    app.activate_extract_part(Part::Reset);
    assert_eq!(
        app.bars.extract.draft.as_ref().unwrap().rules,
        ExtractRules::default()
    );
    app.close_extract_options();
    assert_eq!(app.config.extract, Some(rules));
    app.extract_command(MenuCommand::Extract(0));
    app.activate_extract_part(Part::Reset);
    app.confirm_extract_options();
    assert_eq!(app.config.extract, Some(ExtractRules::default()));
    assert!(app.bars.extract.job.is_none());
}

#[test]
fn extract_draft_controls_and_ignore_list_follow_statistics() {
    let mut app = source();
    app.extract_command(MenuCommand::Extract(0));
    shoot_if_asked(&mut app, "离屏-提取选项默认");
    let draft = app.bars.extract.draft.as_ref().unwrap();
    assert!(draft.enabled(Part::Before));
    assert!(!draft.enabled(Part::Separator));
    assert!(!draft.enabled(Part::IgnoreInput));
    app.activate_extract_part(Part::Statistics);
    let draft = app.bars.extract.draft.as_mut().unwrap();
    assert!(!draft.enabled(Part::Before));
    assert!(!draft.enabled(Part::Mode));
    assert!(draft.enabled(Part::Csv));
    draft.fields[4].set_text("CAT");
    app.activate_extract_part(Part::Add);
    app.bars.extract.draft.as_mut().unwrap().fields[4].set_text("cat");
    app.activate_extract_part(Part::Add);
    let draft = app.bars.extract.draft.as_ref().unwrap();
    assert_eq!(draft.rules.ignored, ["CAT"]);
    assert!(draft.error.is_some());
    shoot_if_asked(&mut app, "离屏-统计与忽略列表");
    app.activate_extract_part(Part::Delete);
    assert!(
        app.bars
            .extract
            .draft
            .as_ref()
            .unwrap()
            .rules
            .ignored
            .is_empty()
    );
}

#[test]
fn extract_invalid_draft_and_write_failure_keep_dialog_open() {
    let dir = sample_folder("extract-save-failure");
    let mut app = source();
    app.store.config_path = Some(dir.clone());
    app.extract_command(MenuCommand::Extract(0));
    for value in ["-1", "1.5", "1001", "184467440737095516160", ""] {
        app.bars.extract.draft.as_mut().unwrap().fields[0].set_text(value);
        app.confirm_extract_options();
        assert!(app.bars.extract.draft.as_ref().unwrap().error.is_some());
        assert!(app.config.extract.is_none());
    }
    app.bars.extract.draft.as_mut().unwrap().fields[0].set_text("2");
    app.confirm_extract_options();
    assert!(app.bars.extract.draft.as_ref().unwrap().error.is_some());
    assert!(app.config.extract.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn extract_settings_survive_reload_and_keep_unknown_keys() {
    let dir = sample_folder("extract-save");
    let path = dir.join("config.json");
    std::fs::write(
        &path,
        r#"{"extract":{"futureRule":42},"editor":{"tabWidth":8},"futureSection":{"value":true}}"#,
    )
    .unwrap();
    let mut app = source();
    app.store.config_path = Some(path.clone());
    app.extract_command(MenuCommand::Extract(0));
    let draft = app.bars.extract.draft.as_mut().unwrap();
    draft.rules.mode = ExtractMode::Lines;
    draft.fields[0].set_text("1");
    draft.fields[2].set_text("\\n");
    app.confirm_extract_options();
    assert!(app.bars.extract.draft.is_none());
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("futureRule"));
    assert!(text.contains("futureSection"));
    let reloaded = Config::parse(&text).0;
    assert_eq!(reloaded.extract, app.config.extract);
    assert_eq!(app.config.tab_width, Some(8));
    assert_eq!(reloaded.extract.unwrap().separator, "\\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn extract_late_completion_after_cancel_or_source_close_is_discarded() {
    let mut app = source();
    let count = app.editor.documents.len();
    app.start_extract();
    app.cancel_extract();
    app.extract_tick(Instant::now());
    assert_eq!(app.editor.documents.len(), count);
    app.start_extract();
    let source = app.editor.active.unwrap();
    app.editor.close(source);
    finish(&mut app);
    assert!(app.editor.documents.is_empty());
}

#[test]
fn extract_new_documents_are_unique_and_use_click_snapshot() {
    let mut app = source();
    app.config.extract = Some(ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    });
    let source = app.editor.active().unwrap().id;
    app.start_extract();
    app.editor
        .active_mut()
        .unwrap()
        .execute(Command::Insert(" id=C".into()), 10, 4);
    app.bars.find.input.set_text("不存在");
    finish(&mut app);
    let first = app.editor.active().unwrap();
    assert_eq!(
        first.text().substring(0, first.text().end_pos()),
        "id=A\nid=A\nid=B\nid=A\n"
    );
    let first_id = first.id;
    app.editor.active = app.editor.index_of(source);
    app.bars.find.input.set_text("id=[A-Z]");
    app.start_extract();
    finish(&mut app);
    assert_ne!(app.editor.active().unwrap().id, first_id);
    assert!(app.editor.document(first_id).is_some());
}

#[test]
fn extract_long_ignore_list_scrolls_without_changing_selection() {
    let mut app = source();
    app.config.extract = Some(ExtractRules {
        statistics: true,
        ignored: (0..10).map(|number| format!("忽略{number}")).collect(),
        ..Default::default()
    });
    app.extract_command(MenuCommand::Extract(0));
    let list = app.extract_geometry().list;
    app.scroll_extract_options_at(list.x + 4.0, list.y + 4.0, -56.0);
    let draft = app.bars.extract.draft.as_ref().unwrap();
    assert_eq!(draft.list_scroll, 2);
    assert_eq!(draft.selected, None);
    app.click_extract_options(list.x + 4.0, list.y + 4.0);
    assert_eq!(app.bars.extract.draft.as_ref().unwrap().selected, Some(2));
    app.activate_extract_part(Part::Delete);
    let draft = app.bars.extract.draft.as_ref().unwrap();
    assert_eq!(draft.rules.ignored.len(), 9);
    assert!(!draft.rules.ignored.iter().any(|value| value == "忽略2"));
}

#[test]
fn extract_completion_keeps_an_open_options_draft_editable() {
    let mut app = source();
    app.start_extract();
    app.extract_command(MenuCommand::Extract(0));
    app.activate_extract_part(Part::Before);
    finish(&mut app);
    assert_eq!(app.focus, Focus::Dialog);
    app.edit_field(|field| {
        field.set_text("7");
        true
    });
    assert_eq!(
        app.bars.extract.draft.as_ref().unwrap().fields[0].text(),
        "7"
    );
}

#[test]
fn extract_keyboard_reaches_both_actions_with_replace_open() {
    use winit::keyboard::{Key, NamedKey};
    let mut app = source();
    app.bars.find.replace_open = true;
    app.move_search_focus(false);
    assert_eq!(app.focus, Focus::Replace);
    app.move_search_focus(false);
    assert_eq!(app.bars.extract.button_focus, Some(false));
    assert!(app.focused_field().is_none());
    app.extract_button_key(&Key::Named(NamedKey::ArrowDown));
    assert!(app.bars.extract.job.is_none());
    app.move_search_focus(false);
    assert_eq!(app.bars.extract.button_focus, Some(true));
    app.extract_button_key(&Key::Named(NamedKey::ArrowDown));
    assert!(app.overlays.context_menu.is_some());
    app.run_menu_command(MenuCommand::Extract(0));
    app.close_extract_options();
    app.open_find(false, false);
    assert_eq!(app.bars.extract.button_focus, None);
    assert!(app.focused_field().is_some());
    app.move_search_focus(true);
    assert_eq!(app.bars.extract.button_focus, Some(true));
}

#[test]
fn extract_readonly_source_ignores_selection_and_line_filter() {
    let mut app = source();
    let source = app.editor.active().unwrap().id;
    app.editor.active_mut().unwrap().selection = Selection::new(0, 2);
    app.editor.active_mut().unwrap().readonly = true;
    app.press_search_button(SearchButton::Filter);
    let original_selection = app.editor.active().unwrap().selection;
    app.config.extract = Some(ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    });
    app.start_extract();
    finish(&mut app);
    let result = app.editor.active().unwrap();
    assert_eq!(
        result.text().substring(0, result.text().end_pos()),
        "id=A\nid=A\nid=B\nid=A\n"
    );
    let source = app.editor.document(source).unwrap();
    assert_eq!(source.selection, original_selection);
    assert!(source.readonly);
}

#[test]
fn extract_preview_is_refused_and_source_mode_recovers() {
    let mut app = source();
    let doc = app.editor.active_mut().unwrap();
    doc.set_language("sample.md");
    doc.set_preview_mode(winc_editor::PreviewMode::Preview);
    assert!(!app.can_extract());
    app.start_extract();
    assert!(app.bars.extract.job.is_none());
    app.editor
        .active_mut()
        .unwrap()
        .set_preview_mode(winc_editor::PreviewMode::Source);
    assert!(app.can_extract());
}

#[test]
fn extract_workspace_switch_discards_pending_result() {
    let dir = sample_folder("extract-workspace-change");
    let mut app = source();
    app.start_extract();
    app.open_folder_now(&dir);
    finish(&mut app);
    assert!(
        app.editor
            .documents
            .iter()
            .all(|doc| !doc.name().starts_with("提取结果"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn extract_output_data_replaces_only_after_success() {
    let mut app = source();
    app.config.extract = Some(ExtractRules {
        output_panel: true,
        statistics: true,
        ..Default::default()
    });
    app.start_extract();
    finish(&mut app);
    let first = app.bars.extract.last.as_ref().unwrap().result.text.clone();
    assert_eq!(first, "字符串,次数\nid=A,3\nid=B,1\n");
    for query in ["不存在", "["] {
        app.bars.find.input.set_text(query);
        app.start_extract();
        finish(&mut app);
        assert_eq!(app.bars.extract.last.as_ref().unwrap().result.text, first);
    }
    app.bars.find.input.set_text("id=B");
    app.start_extract();
    app.cancel_extract();
    assert_eq!(app.bars.extract.last.as_ref().unwrap().result.text, first);
    app.start_extract();
    finish(&mut app);
    assert_eq!(
        app.bars.extract.last.as_ref().unwrap().result.text,
        "字符串,次数\nid=B,1\n"
    );
    assert_eq!(app.editor.documents.len(), 1);
}

#[test]
fn extract_draft_keeps_valid_disabled_values_and_numeric_zero() {
    let mut draft = Draft::new(ExtractRules::default());
    draft.fields[0].set_text("00");
    draft.fields[1].set_text("000");
    assert!(!draft.enabled(Part::Separator));
    draft.fields[0].set_text("7");
    draft.fields[1].set_text("9");
    draft.rules.statistics = true;
    let rules = draft.validated().unwrap();
    assert_eq!((rules.before, rules.after), (7, 9));
    draft.fields[3].set_text("42");
    draft.rules.statistics = false;
    assert_eq!(draft.validated().unwrap().limit, 42);
    draft.fields[3].set_text("非法整数");
    assert!(draft.validated().is_ok());
    draft.rules.statistics = true;
    assert!(draft.validated().is_err());
}

#[test]
fn extract_draft_scrolls_all_controls_inside_short_windows() {
    let mut app = source();
    app.bars.extract.draft = Some(Draft::new(ExtractRules::default()));
    app.frame.renderer = Some(offscreen(&app, (480.0, 360.0), SCALE));
    app.relayout();
    app.scroll_extract_options(-1000.0);
    let geometry = app.extract_geometry();
    assert!(geometry.card.y >= crate::theme::TOP_BAR_END);
    assert!(geometry.card.bottom() <= app.layout.window.bottom());
    let input = geometry.rect(Part::IgnoreInput);
    assert!(input.y >= geometry.body.y && input.bottom() <= geometry.body.bottom());
    assert!(geometry.rect(Part::Confirm).bottom() <= geometry.card.bottom());
    shoot_if_asked(&mut app, "离屏-窄窗口提取选项");
}
