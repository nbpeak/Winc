use super::{Env, ShellKind, quote};
use std::collections::BTreeSet;
use winc_i18n::t;

#[derive(Debug, PartialEq, Eq)]
enum Part<'a> {
    Literal(&'a str),
    Reference(&'a str),
}

fn name(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn parts(value: &str) -> Vec<Part<'_>> {
    let bytes = value.as_bytes();
    let mut result = Vec::new();
    let (mut at, mut literal) = (0, 0);
    while at < bytes.len() {
        if bytes[at] != b'$' {
            at += 1;
            continue;
        }
        let start = at + 1;
        let reference = if bytes.get(start) == Some(&b'{') {
            value[start + 1..].find('}').and_then(|length| {
                let end = start + 1 + length;
                name(&value[start + 1..end]).then_some((start + 1, end, end + 1))
            })
        } else {
            let mut end = start;
            while bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
            {
                end += 1;
            }
            name(&value[start..end]).then_some((start, end, end))
        };
        if let Some((start, end, next)) = reference {
            if literal < at {
                result.push(Part::Literal(&value[literal..at]));
            }
            result.push(Part::Reference(&value[start..end]));
            at = next;
            literal = next;
        } else {
            at += 1;
        }
    }
    if literal < value.len() || result.is_empty() {
        result.push(Part::Literal(&value[literal..]));
    }
    result
}

pub(super) fn prepare(
    values: &[(String, String)],
    kind: ShellKind,
    line: String,
    env: &mut Env,
    options: &[Vec<u8>],
) -> Result<String, String> {
    if values.is_empty() {
        return Ok(line);
    }
    let insensitive = matches!(kind, ShellKind::PowerShell | ShellKind::Cmd);
    let equal = |a: &str, b: &str| {
        if insensitive {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    for (at, (key, _)) in values.iter().enumerate() {
        if !name(key) || values[..at].iter().any(|(old, _)| equal(old, key)) {
            return Err(t!("terminal-run-env-name", variable = key.as_str()));
        }
    }
    let parsed: Vec<_> = values.iter().map(|(_, value)| parts(value)).collect();
    let mut required = BTreeSet::new();
    let dependencies: Vec<Vec<usize>> = parsed
        .iter()
        .enumerate()
        .map(|(at, parts)| {
            parts
                .iter()
                .filter_map(|part| {
                    let Part::Reference(key) = part else {
                        return None;
                    };
                    match values.iter().position(|(name, _)| equal(name, key)) {
                        Some(index) if index != at => Some(index),
                        _ => {
                            required.insert(*key);
                            None
                        }
                    }
                })
                .collect()
        })
        .collect();
    let mut order = Vec::with_capacity(values.len());
    let mut done = vec![false; values.len()];
    while order.len() < values.len() {
        let next = (0..values.len())
            .find(|&at| !done[at] && dependencies[at].iter().all(|&dep| done[dep]));
        let Some(next) = next else {
            let variable = values
                .iter()
                .enumerate()
                .filter(|(at, _)| !done[*at])
                .map(|(_, (key, _))| key.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(t!("terminal-run-env-cycle", variable = variable.as_str()));
        };
        order.push(next);
        done[next] = true;
    }
    let mut code = String::new();
    let mut prefix = "_WINC_RUN_VALUE_".to_owned();
    while env.iter().any(|(key, _)| {
        String::from_utf8_lossy(key)
            .to_ascii_uppercase()
            .starts_with(&prefix)
    }) || values
        .iter()
        .any(|(key, _)| key.to_ascii_uppercase().starts_with(&prefix))
        || required
            .iter()
            .any(|key| key.to_ascii_uppercase().starts_with(&prefix))
    {
        prefix.push('_');
    }
    let mut stored = 0;
    let mut store = |value: String| {
        let key = format!("{prefix}{stored}");
        stored += 1;
        env.push((key.clone().into_bytes(), value.into_bytes()));
        key
    };
    if kind == ShellKind::Cmd {
        code.push_str("setlocal EnableExtensions EnableDelayedExpansion & ");
    }
    for key in required {
        let message = t!("terminal-run-env-unknown", variable = key);
        match kind {
            ShellKind::PowerShell => code.push_str(&format!(
                "if ($null -eq [Environment]::GetEnvironmentVariable('{}', 'Process')) {{ [Console]::Error.WriteLine({}); exit 1 }}; ",
                key, quote(&message, kind)
            )),
            ShellKind::Cmd => {
                let message = store(message);
                code.push_str(&format!("if not defined {key} (echo(!{message}! 1>&2 & exit /b 1) & "));
            }
            ShellKind::Fish => code.push_str(&format!(
                "if not set -q {key}; printf '%s\\n' {} >&2; exit 1; end; ", quote(&message, kind)
            )),
            ShellKind::Posix | ShellKind::Wsl => code.push_str(&format!(
                "if [ \"${{{key}+x}}\" != x ]; then printf '%s\\n' {} >&2; exit 1; fi; ", quote(&message, kind)
            )),
        }
    }
    for at in order {
        let key = &values[at].0;
        let value: Vec<_> = parsed[at]
            .iter()
            .map(|part| match (kind, part) {
                (ShellKind::Cmd, Part::Literal(value)) => {
                    format!("!{}!", store((*value).to_owned()))
                }
                (ShellKind::Cmd, Part::Reference(key)) => format!("!{key}!"),
                (ShellKind::PowerShell, Part::Reference(key)) => {
                    format!("[string][Environment]::GetEnvironmentVariable('{key}', 'Process')")
                }
                (ShellKind::Fish, Part::Reference(key)) => format!("\"${key}\""),
                (_, Part::Reference(key)) => format!("\"${{{key}}}\""),
                (ShellKind::PowerShell, Part::Literal(value)) => {
                    format!("'{}'", value.replace('\'', "''"))
                }
                (_, Part::Literal(value)) => quote(value, kind),
            })
            .collect();
        match kind {
            ShellKind::PowerShell => code.push_str(&format!(
                "[Environment]::SetEnvironmentVariable('{key}', ({}), 'Process'); ",
                value.join(" + ")
            )),
            ShellKind::Cmd => code.push_str(&format!("set \"{key}={}\" & ", value.concat())),
            ShellKind::Fish => code.push_str(&format!("set -gx {key} {}; ", value.concat())),
            ShellKind::Posix | ShellKind::Wsl => {
                code.push_str(&format!("export {key}={}; ", value.concat()))
            }
        }
    }
    if kind == ShellKind::Cmd {
        let command = store(line);
        let switches: String = options
            .iter()
            .filter_map(|option| {
                let option = std::str::from_utf8(option).ok()?;
                matches!(
                    option.to_ascii_lowercase().as_str(),
                    "/v:on" | "/v:off" | "/e:on" | "/e:off"
                )
                .then(|| format!(" {option}"))
            })
            .collect();
        code.push_str(&format!("\"%ComSpec%\" /D{switches} /S /C \"!{command}!\""));
    } else {
        code.push_str(&line);
    }
    Ok(code)
}

#[cfg(test)]
mod tests;
