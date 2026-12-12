use super::terminal;

#[test]
fn precise_column_controls_withdraw_live_output_without_touching_the_grid() {
    for control in [
        "\x1b[8G", "\x1b[8`", "\x1b[3C", "\x1b[3a", "\x1b[3D", "\x1b[I", "\x1b[Z", "\x1b[6n",
        "\x1b[?6n",
    ] {
        let mut tracked = terminal(89, 12, 30);
        let mut native = terminal(89, 12, 30);
        let text = format!("{} RIGHT_END 界", "0123456789".repeat(10));
        tracked.feed(text.as_bytes());
        native.feed(text.as_bytes());
        tracked.take_output();
        tracked.take_frame();
        native.user_input();
        for byte in control.bytes() {
            tracked.feed(&[byte]);
            native.feed(&[byte]);
        }
        let batch = tracked.take_output().unwrap();
        assert!(batch.interactive, "{control:?}");
        assert!(!batch.withdrawn.is_empty(), "{control:?}");
        assert_eq!(tracked.screen_text(), native.screen_text(), "{control:?}");
        assert_eq!(
            tracked.take_responses(),
            native.take_responses(),
            "{control:?}"
        );
        let frame = tracked
            .take_frame()
            .expect("query-only fallback must publish invalidated row references");
        assert!(
            frame.lines.iter().all(|(_, line)| line.output.id == 0),
            "{control:?}"
        );
    }
}

#[test]
fn ordinary_styles_progress_and_non_position_queries_stay_readable() {
    let mut term = terminal(89, 12, 30);
    for text in [
        "plain log\r\n",
        "\x1b[31mred\x1b[0m \x1b[1mbold\x1b[0m\r\n",
        "progress 10%\r\x1b[Kprogress 100%\r\n",
        "\x1b[5n\x1b[?996n\x1b[c\x1b[>c",
    ] {
        term.feed(text.as_bytes());
        if let Some(batch) = term.take_output() {
            assert!(!batch.interactive, "{text:?}");
            assert!(batch.withdrawn.is_empty(), "{text:?}");
        }
    }
}
