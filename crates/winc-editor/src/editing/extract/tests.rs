use super::*;
use ropey::Rope;
use winc_config::ExtractCsv;
use winc_core::text::EditBuffer;

fn run(text: &str, query: &str, rules: &ExtractRules) -> ResultText {
    let content = Content::Rope(Rope::from_str(text));
    request(&content, query, rules, Limits::default()).unwrap()
}

fn request(
    content: &Content,
    query: &str,
    rules: &ExtractRules,
    limits: Limits,
) -> Result<ResultText, Error> {
    Request {
        content,
        name: "a.log",
        query,
        options: Options {
            case_sensitive: false,
            whole_word: false,
            regex: true,
        },
        rules,
        ending: LineEnding::Lf,
        limits,
        cancelled: &AtomicBool::new(false),
        progress: &AtomicUsize::new(0),
    }
    .run()
}

const SAMPLE: &str = "开始\n  id=A  id=A\n中间\nid=B\n结束\n无关\nid=A";

#[test]
fn four_modes_keep_full_matches_and_original_whitespace() {
    for (mode, expected, records) in [
        (
            ExtractMode::LocatedLines,
            "a.log:2:  id=A  id=A\na.log:4:id=B\na.log:7:id=A\n",
            3,
        ),
        (ExtractMode::FileName, "a.log\n", 1),
        (ExtractMode::Lines, "  id=A  id=A\nid=B\nid=A\n", 3),
        (ExtractMode::Matches, "id=A\nid=A\nid=B\nid=A\n", 4),
    ] {
        let result = run(
            SAMPLE,
            "id=[A-Z]",
            &ExtractRules {
                mode,
                ..Default::default()
            },
        );
        assert_eq!(result.text, expected);
        assert_eq!(result.matches, 4);
        assert_eq!(result.records, records);
    }
    let text = format!("\t  {}tail", "x".repeat(30_000));
    let result = run(
        &text,
        "tail",
        &ExtractRules {
            mode: ExtractMode::Lines,
            ..Default::default()
        },
    );
    assert_eq!(result.text, format!("{text}\n"));
}

#[test]
fn contexts_merge_adjacent_and_overlapping_ranges() {
    let mut rules = ExtractRules {
        mode: ExtractMode::Lines,
        before: 1,
        ..Default::default()
    };
    assert_eq!(
        run(SAMPLE, "id=[A-Z]", &rules).text,
        "开始\n  id=A  id=A\n中间\nid=B\n----\n无关\nid=A\n"
    );
    rules.separator = "\\n".into();
    assert!(run(SAMPLE, "id=[A-Z]", &rules).text.contains("\n\\n\n"));
    rules.separator.clear();
    assert_eq!(
        run(SAMPLE, "id=[A-Z]", &rules).text,
        "开始\n  id=A  id=A\n中间\nid=B\n无关\nid=A\n"
    );
    rules.after = 1000;
    rules.before = 1000;
    assert_eq!(run(SAMPLE, "id=[A-Z]", &rules).text, format!("{SAMPLE}\n"));
    rules.before = 0;
    rules.after = 0;
    rules.separator = "不可出现".into();
    assert!(!run(SAMPLE, "id=[A-Z]", &rules).text.contains("不可出现"));
}

#[test]
fn statistics_use_full_match_simple_folding_and_exact_ignored_items() {
    let mut rules = ExtractRules {
        statistics: true,
        ..Default::default()
    };
    assert_eq!(
        run("Cat cat CAT dog cat", "cat|dog", &rules).text,
        "字符串,次数\nCat,4\ndog,1\n"
    );
    rules.ignored = vec!["CAT".into()];
    let result = run("Cat cat CAT dog cat", "cat|dog", &rules);
    assert_eq!(result.text, "字符串,次数\ndog,1\n");
    assert_eq!(result.matches, 5);
    rules.ignored = vec!["at".into(), " cat ".into()];
    assert!(
        run("Cat cat CAT dog cat", "cat|dog", &rules)
            .text
            .contains("Cat,4")
    );
    rules.ignored.clear();
    assert_eq!(
        run("Σ σ ς K k K ß ss", "\\w+", &rules).text,
        "字符串,次数\nΣ,3\nK,3\nß,1\nss,1\n"
    );
    rules.ignored = vec!["ς".into(), "K".into()];
    assert_eq!(
        run("Σ σ ς K k K ß ss", "\\w+", &rules).text,
        "字符串,次数\nß,1\nss,1\n"
    );
}

#[test]
fn scans_past_ten_thousand_and_ranks_after_complete_scan() {
    let text = format!("{}{}", "a\n".repeat(10_001), "b\n".repeat(10_002));
    let mut rules = ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    };
    let result = run(&text, "[ab]", &rules);
    assert_eq!(result.matches, 20_003);
    assert_eq!(result.text, text);
    rules.statistics = true;
    rules.limit = 1;
    assert_eq!(run(&text, "[ab]", &rules).text, "字符串,次数\nb,10002\n");
    assert_eq!(
        run("b a c a b c", "\\w+", &rules).text,
        "字符串,次数\nb,2\n"
    );
}

#[test]
fn csv_escapes_each_delimiter_quotes_and_multiline_fields() {
    for (csv, separator) in [
        (ExtractCsv::Comma, ','),
        (ExtractCsv::Tab, '\t'),
        (ExtractCsv::Semicolon, ';'),
    ] {
        let rules = ExtractRules {
            statistics: true,
            csv,
            ..Default::default()
        };
        let text = format!("a{separator}b\na{separator}b\n他说\"好\"");
        assert_eq!(
            run(&text, ".+", &rules).text,
            format!(
                "字符串{separator}次数\n\"a{separator}b\"{separator}2\n\"他说\"\"好\"\"\"{separator}1\n"
            )
        );
        assert_eq!(
            run("甲\n乙", "甲\\n乙", &rules).text,
            format!("字符串{separator}次数\n\"甲\n乙\"{separator}1\n")
        );
    }
}

#[test]
fn empty_matches_count_without_hanging_and_statistics_exclude_them() {
    let mut rules = ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    };
    for (text, pattern, expected) in [
        ("a\nb\n", "^", 3),
        ("aaa", "(?=a)", 3),
        ("", "^", 1),
        ("a\nb", "$", 2),
    ] {
        let result = run(text, pattern, &rules);
        assert_eq!(result.matches, expected);
        assert_eq!(result.empty_matches, expected);
        assert_eq!(result.text, "\n".repeat(expected));
    }
    rules.statistics = true;
    assert_eq!(run("aaa", "(?=a)", &rules).text, "字符串,次数\n");
}

#[test]
fn multiline_maps_original_endings_and_excludes_next_line_at_boundary() {
    for ending in [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr] {
        let newline = ending.as_str();
        let text = format!("α{newline}foo{newline}bar{newline}末尾");
        let content = Content::Rope(Rope::from_str(&text));
        let rules = ExtractRules {
            mode: ExtractMode::Matches,
            ..Default::default()
        };
        let mut request = Request {
            content: &content,
            name: "a.log",
            query: "foo\\nbar",
            options: Options {
                regex: true,
                whole_word: false,
                case_sensitive: true,
            },
            rules: &rules,
            ending,
            limits: Limits::default(),
            cancelled: &AtomicBool::new(false),
            progress: &AtomicUsize::new(0),
        };
        assert_eq!(
            request.run().unwrap().text,
            format!("foo{newline}bar{newline}")
        );
        let lines_rules = ExtractRules {
            mode: ExtractMode::Lines,
            ..Default::default()
        };
        request.rules = &lines_rules;
        request.query = "foo\\n";
        assert_eq!(request.run().unwrap().text, format!("foo{newline}"));
    }
}

#[test]
fn budgets_cancel_and_invalid_queries_do_not_return_partial_results() {
    let content = Content::Rope(Rope::from_str("a b c"));
    let mut rules = ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    };
    assert_eq!(
        request(&content, "[", &rules, Limits::default()).unwrap_err(),
        Error::Pattern(
            Matcher::new(
                "[",
                Options {
                    regex: true,
                    whole_word: false,
                    case_sensitive: false
                }
            )
            .unwrap_err()
        )
    );
    assert_eq!(
        request(&content, "", &rules, Limits::default()).unwrap_err(),
        Error::EmptyQuery
    );
    assert_eq!(
        request(
            &content,
            ".",
            &rules,
            Limits {
                output_bytes: 1,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::OutputLimit
    );
    rules.statistics = true;
    assert_eq!(
        request(
            &content,
            "\\w+",
            &rules,
            Limits {
                distinct: 2,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::DistinctLimit
    );
    assert_eq!(
        request(
            &content,
            "\\w+",
            &rules,
            Limits {
                working_bytes: 2,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::WorkingLimit
    );
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        Request {
            content: &content,
            name: "a",
            query: "a",
            options: Options {
                regex: false,
                whole_word: false,
                case_sensitive: true
            },
            rules: &rules,
            ending: LineEnding::Lf,
            limits: Limits::default(),
            cancelled: &cancelled,
            progress: &AtomicUsize::new(0)
        }
        .run()
        .unwrap_err(),
        Error::Cancelled
    );
}

#[test]
fn large_snapshot_keeps_edits_and_rejects_changed_original() {
    let dir = crate::test_util::scratch("提取大文件");
    let path = dir.join("a.log");
    let text = format!("{}末尾命中", "无关\r\n".repeat(2_200_000));
    std::fs::write(&path, text).unwrap();
    let large = crate::LargeText::open(std::fs::File::open(&path).unwrap()).unwrap();
    let mut content = Content::Large(Box::new(large));
    content.replace(0, 2, "未保存命中");
    let copy = snapshot(&content).unwrap();
    content.replace(0, 5, "后来内容");
    let rules = ExtractRules {
        mode: ExtractMode::Lines,
        ..Default::default()
    };
    let result = request(&copy, "命中", &rules, Limits::default()).unwrap();
    assert_eq!(result.matches, 2);
    assert_eq!(result.text, "未保存命中\n末尾命中\n");
    assert_eq!(
        request(&copy, "无关\\n无关", &rules, Limits::default()).unwrap_err(),
        Error::LargeMultiline
    );
    std::fs::write(&path, "缩短").unwrap();
    assert_eq!(
        request(&copy, "命中", &rules, Limits::default()).unwrap_err(),
        Error::SourceChanged
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rejects_overlong_original_and_bounds_added_line_buffer() {
    let dir = crate::test_util::scratch("提取长行");
    let path = dir.join("a.log");
    std::fs::write(&path, "x".repeat((16 << 20) + 1)).unwrap();
    let content = Content::Large(Box::new(
        crate::LargeText::open(std::fs::File::open(&path).unwrap()).unwrap(),
    ));
    let rules = ExtractRules {
        mode: ExtractMode::FileName,
        ..Default::default()
    };
    assert_eq!(
        request(&content, "x", &rules, Limits::default()).unwrap_err(),
        Error::OverlongLine
    );
    std::fs::write(&path, "a\n").unwrap();
    let mut content = Content::Large(Box::new(
        crate::LargeText::open(std::fs::File::open(&path).unwrap()).unwrap(),
    ));
    content.replace(0, 1, &"x".repeat(1024));
    assert_eq!(
        request(
            &content,
            "x",
            &rules,
            Limits {
                working_bytes: 512,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::WorkingLimit
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn backtracking_failure_does_not_publish_an_incomplete_result() {
    let content = Content::Rope(Rope::from_str(&format!("{}b", "a".repeat(64))));
    let rules = ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    };
    assert_eq!(
        request(
            &content,
            r"^(a|aa(?=a))*(?=b)(?!b)",
            &rules,
            Limits::default()
        )
        .unwrap_err(),
        Error::Backtracking
    );
}

#[test]
fn statistics_default_distinct_budget_has_an_exact_boundary() {
    use std::fmt::Write;
    let mut text = String::new();
    for number in 0..100_000 {
        writeln!(&mut text, "{number}").unwrap();
    }
    let rules = ExtractRules {
        statistics: true,
        limit: 1,
        ..Default::default()
    };
    let content = Content::Rope(Rope::from_str(&text));
    assert_eq!(
        request(&content, "[0-9]+", &rules, Limits::default())
            .unwrap()
            .text,
        "字符串,次数\n0,1\n"
    );
    text.push_str("100000\n");
    let content = Content::Rope(Rope::from_str(&text));
    assert_eq!(
        request(&content, "[0-9]+", &rules, Limits::default()).unwrap_err(),
        Error::DistinctLimit
    );
}

#[cfg(unix)]
#[test]
fn disconnected_remote_large_snapshot_uses_local_mirror_and_unsaved_edits() {
    use std::os::unix::ffi::OsStrExt;
    let dir = crate::test_util::scratch("提取远端镜像");
    let path = dir.join("remote.log");
    let text = format!("{}远端命中", "无关\n".repeat(2_500_000));
    std::fs::write(&path, text).unwrap();
    let target = crate::test_util::loopback("extract-remote-snapshot");
    let far = winc_backend::virtual_path(&target, path.as_os_str().as_bytes());
    let mut document = crate::Document::open(crate::DocumentId(1), far).unwrap();
    assert!(document.is_large());
    document.execute(crate::Command::Insert("本地未保存命中\n".into()), 10, 4);
    winc_backend::remote::disconnect(&target);
    winc_backend::remote::forbid_blocking();
    let content = snapshot(document.text()).unwrap();
    let rules = ExtractRules {
        mode: ExtractMode::Lines,
        ..Default::default()
    };
    let result = request(&content, "命中", &rules, Limits::default()).unwrap();
    assert_eq!(result.matches, 2);
    assert_eq!(result.text, "本地未保存命中\n远端命中\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancellation_during_scan_discards_output() {
    let content = Content::Rope(Rope::from_str(&"a\n".repeat(500_000)));
    let cancelled = AtomicBool::new(false);
    let progress = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while progress.load(Ordering::Relaxed) < 1000 {
                std::thread::yield_now();
            }
            cancelled.store(true, Ordering::Relaxed);
        });
        let rules = ExtractRules {
            mode: ExtractMode::Matches,
            ..Default::default()
        };
        let result = Request {
            content: &content,
            name: "a",
            query: "a",
            options: Options {
                regex: false,
                whole_word: false,
                case_sensitive: true,
            },
            rules: &rules,
            ending: LineEnding::Lf,
            limits: Limits::default(),
            cancelled: &cancelled,
            progress: &progress,
        }
        .run();
        assert_eq!(result.unwrap_err(), Error::Cancelled);
    });
}

#[test]
fn exact_budget_and_whole_word_keep_source_offsets() {
    let content = Content::Rope(Rope::from_str("猫 Cat cat scatter CAT dog"));
    let rules = ExtractRules {
        statistics: true,
        ..Default::default()
    };
    let result = Request {
        content: &content,
        name: "a",
        query: "cat|dog",
        options: Options {
            regex: true,
            whole_word: true,
            case_sensitive: true,
        },
        rules: &rules,
        ending: LineEnding::Lf,
        limits: Limits::default(),
        cancelled: &AtomicBool::new(false),
        progress: &AtomicUsize::new(0),
    }
    .run()
    .unwrap();
    assert_eq!(result.text, "字符串,次数\ncat,1\ndog,1\n");
    assert_eq!(result.origins[0].source, 6);
    assert_eq!(result.origins[1].source, 22);
    let content = Content::Rope(Rope::from_str("a"));
    let rules = ExtractRules {
        mode: ExtractMode::Matches,
        ..Default::default()
    };
    let bytes = 2 + std::mem::size_of::<Origin>();
    assert_eq!(
        request(
            &content,
            "a",
            &rules,
            Limits {
                output_bytes: bytes,
                ..Default::default()
            }
        )
        .unwrap()
        .text,
        "a\n"
    );
    assert_eq!(
        request(
            &content,
            "a",
            &rules,
            Limits {
                output_bytes: bytes - 1,
                ..Default::default()
            }
        )
        .unwrap_err(),
        Error::OutputLimit
    );
}

#[test]
fn rope_snapshot_retains_unsaved_content() {
    let mut content = Content::Rope(Rope::from_str("磁盘原文"));
    content.replace(0, 4, "未保存内容");
    let copy = snapshot(&content).unwrap();
    content.replace(0, 5, "后续修改");
    assert_eq!(
        request(
            &copy,
            ".+",
            &ExtractRules {
                mode: ExtractMode::Matches,
                ..Default::default()
            },
            Limits::default()
        )
        .unwrap()
        .text,
        "未保存内容\n"
    );
}
