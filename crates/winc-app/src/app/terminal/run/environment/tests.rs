use super::*;

fn prepare(
    values: &[(String, String)],
    kind: ShellKind,
    line: String,
    env: &mut Env,
) -> Result<String, String> {
    super::prepare(values, kind, line, env, &[])
}

#[test]
fn cmd_preserves_configured_expansion_switches_for_the_user_command() {
    let script = super::prepare(
        &values(&[("VALUE", "data")]),
        ShellKind::Cmd,
        "echo !VALUE!".into(),
        &mut Vec::new(),
        &[b"/V:ON".to_vec(), b"/E:OFF".to_vec()],
    )
    .unwrap();
    assert!(script.contains(" /D /V:ON /E:OFF /S /C "));
}

fn values(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(key, value)| ((*key).into(), (*value).into()))
        .collect()
}

#[test]
fn references_are_limited_and_other_text_stays_literal() {
    assert_eq!(
        parts("$A/${B}/$(touch x)/${C:-x}/$9/你好"),
        [
            Part::Reference("A"),
            Part::Literal("/"),
            Part::Reference("B"),
            Part::Literal("/$(touch x)/${C:-x}/$9/你好")
        ]
    );
}

#[cfg(unix)]
fn posix(entries: &[(&str, &str)], command: &str) -> std::process::Output {
    let script = prepare(
        &values(entries),
        ShellKind::Posix,
        command.into(),
        &mut Vec::new(),
    )
    .unwrap();
    std::process::Command::new("/bin/sh")
        .args(["-c", &script])
        .env_clear()
        .env("HOME", "/base home")
        .env("PATH", "/base/bin:/usr/bin:/bin")
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn dependencies_self_references_and_empty_values_keep_the_shell_base() {
    let result = posix(
        &[
            ("PATH", "$JAVA_HOME/bin:${M2_HOME}/bin:$PATH"),
            ("M2_HOME", "${HOME}/maven"),
            ("JAVA_HOME", "$HOME/jdk8"),
            ("EMPTY", ""),
            ("COPY", "$EMPTY"),
        ],
        "printf '%s\\n%s\\n' \"$PATH\" \"<$COPY>\"",
    );
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "/base home/jdk8/bin:/base home/maven/bin:/base/bin:/usr/bin:/bin\n<>\n"
    );
}

#[cfg(unix)]
#[test]
fn literal_values_cannot_execute_and_keep_quotes_spaces_and_newlines() {
    let literal = "a ' \" ; $(printf EXECUTED >&2) `printf EXECUTED >&2`\n雪\\end %PATH% !PATH!";
    let result = posix(&[("DATA", literal)], "printf '%s' \"$DATA\"");
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    assert_eq!(String::from_utf8(result.stdout).unwrap(), literal);
}

#[cfg(unix)]
#[test]
fn missing_base_variables_prevent_the_user_command() {
    let result = posix(&[("VALUE", "$WENV_MISSING_123")], "printf SHOULD_NOT_RUN");
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("WENV_MISSING_123")
    );
}

#[test]
fn cycles_and_invalid_or_duplicate_names_fail_before_launch() {
    for entries in [
        values(&[("A", "$B"), ("B", "${A}")]),
        values(&[("a;b", "x")]),
    ] {
        assert!(
            prepare(
                &entries,
                ShellKind::Posix,
                "echo no".into(),
                &mut Vec::new()
            )
            .is_err()
        );
    }
    assert!(
        prepare(
            &values(&[("Path", "a"), ("PATH", "b")]),
            ShellKind::Cmd,
            "echo no".into(),
            &mut Vec::new()
        )
        .is_err()
    );
    assert!(
        prepare(
            &values(&[("A", "$A")]),
            ShellKind::Posix,
            "echo yes".into(),
            &mut Vec::new()
        )
        .is_ok()
    );
}

#[test]
fn powershell_uses_literal_expressions_and_process_environment_lookups() {
    let script = prepare(
        &values(&[("B", "$a"), ("A", "it's $(bad)\n雪")]),
        ShellKind::PowerShell,
        "Write-Output $env:B".into(),
        &mut Vec::new(),
    )
    .unwrap();
    assert!(script.contains("('it''s $(bad)\n雪')"));
    assert!(script.contains("[string][Environment]::GetEnvironmentVariable('a', 'Process')"));
    assert!(
        script.find("SetEnvironmentVariable('A'").unwrap()
            < script.find("SetEnvironmentVariable('B'").unwrap()
    );
    assert!(!script.contains("export "));
}

#[test]
fn cmd_keeps_values_and_the_original_command_out_of_bootstrap_syntax() {
    let literal = "a\" & echo BAD & rem !PATH! %PATH%\nline";
    let command = "echo %VALUE% & echo !VALUE!";
    let mut env = Vec::new();
    let script = prepare(
        &values(&[("VALUE", literal), ("PATH", "$PATH;C:\\bin")]),
        ShellKind::Cmd,
        command.into(),
        &mut env,
    )
    .unwrap();
    assert!(!script.contains(literal));
    assert!(!script.contains(command));
    assert!(env.iter().any(|(_, value)| value == literal.as_bytes()));
    assert!(env.iter().any(|(_, value)| value == command.as_bytes()));
    assert!(script.contains("setlocal EnableExtensions EnableDelayedExpansion"));
    assert!(script.contains(" /D /S /C "));
    assert!(!script.contains("export "));
}

#[test]
fn configurations_without_env_keep_the_command_untouched() {
    for kind in [
        ShellKind::Posix,
        ShellKind::Fish,
        ShellKind::PowerShell,
        ShellKind::Cmd,
        ShellKind::Wsl,
    ] {
        let command = "echo $HOME; echo %PATH%; # literal";
        let mut env = vec![(b"A".to_vec(), b"old".to_vec())];
        assert_eq!(
            prepare(&[], kind, command.into(), &mut env).unwrap(),
            command
        );
        assert_eq!(env, [(b"A".to_vec(), b"old".to_vec())]);
    }
}
