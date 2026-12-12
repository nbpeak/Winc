use super::fields::Field;
use super::{Config, Json};

#[doc = "当前文件提取的输出方式。"]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtractMode {
    #[default]
    #[doc = "文件名、行号和原始行。"]
    LocatedLines,
    #[doc = "只输出一次文件名。"]
    FileName,
    #[doc = "原始匹配行。"]
    Lines,
    #[doc = "每处完整匹配字符串。"]
    Matches,
}

#[doc = "统计结果的字段分隔格式。"]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtractCsv {
    #[default]
    #[doc = "逗号。"]
    Comma,
    #[doc = "制表符。"]
    Tab,
    #[doc = "分号。"]
    Semicolon,
}

impl ExtractCsv {
    #[doc = "返回实际分隔字符。"]
    pub fn delimiter(self) -> char {
        match self {
            Self::Comma => ',',
            Self::Tab => '\t',
            Self::Semicolon => ';',
        }
    }
}

#[doc = "当前文件提取规则；打开选项时复制为草稿，确定后才保存。"]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractRules {
    #[doc = "将结果显示在共享底部输出栏。"]
    pub output_panel: bool,
    #[doc = "普通提取的格式。"]
    pub mode: ExtractMode,
    #[doc = "匹配覆盖行之前的上下文，范围 0–1000。"]
    pub before: usize,
    #[doc = "匹配覆盖行之后的上下文，范围 0–1000。"]
    pub after: usize,
    #[doc = "不相邻上下文组之间的字面分隔符。"]
    pub separator: String,
    #[doc = "统计完整匹配字符串的频次。"]
    pub statistics: bool,
    #[doc = "统计输出最多包含的不同字符串数，范围 1–10000。"]
    pub limit: usize,
    #[doc = "统计输出的 CSV 格式。"]
    pub csv: ExtractCsv,
    #[doc = "统计时按完整字符串忽略，大小写规则跟随查询。"]
    pub ignored: Vec<String>,
}

impl Default for ExtractRules {
    fn default() -> Self {
        Self {
            output_panel: false,
            mode: ExtractMode::LocatedLines,
            before: 0,
            after: 0,
            separator: "----".into(),
            statistics: false,
            limit: 100,
            csv: ExtractCsv::Comma,
            ignored: Vec::new(),
        }
    }
}

impl ExtractRules {
    #[doc = "当前模式是否使用上下文。"]
    pub fn uses_context(&self) -> bool {
        !self.statistics && matches!(self.mode, ExtractMode::LocatedLines | ExtractMode::Lines)
    }

    #[doc = "校验当前生效的数值参数。"]
    pub fn valid(&self) -> bool {
        if self.statistics {
            (1..=10_000).contains(&self.limit)
        } else {
            !self.uses_context() || (self.before <= 1000 && self.after <= 1000)
        }
    }
}

fn rules(config: &mut Config) -> &mut ExtractRules {
    config.extract.get_or_insert_default()
}

fn invalid(name: &str, problems: &mut Vec<String>) {
    problems.push(winc_i18n::t!("config-extract-invalid", name = name));
}

fn integer(value: &Json, max: usize, min: usize) -> Option<usize> {
    let Json::Number(number) = value else {
        return None;
    };
    (number.is_finite() && number.fract() == 0.0 && *number >= min as f64 && *number <= max as f64)
        .then_some(*number as usize)
}

macro_rules! boolean {
    ($key:literal, $field:ident) => {
        Field {
            key: $key,
            read: |config, value, name, problems| match value {
                Json::Bool(value) => rules(config).$field = *value,
                _ => invalid(name, problems),
            },
            write: |config| Some(Json::Bool(config.extract.as_ref()?.$field)),
        }
    };
}

macro_rules! number {
    ($key:literal, $field:ident, $min:literal, $max:literal) => {
        Field {
            key: $key,
            read: |config, value, name, problems| {
                if let Some(value) = integer(value, $max, $min) {
                    rules(config).$field = value;
                } else {
                    invalid(name, problems);
                }
            },
            write: |config| Some(Json::Number(config.extract.as_ref()?.$field as f64)),
        }
    };
}

pub(super) const FIELDS: &[Field] = &[
    boolean!("outputPanel", output_panel),
    boolean!("statistics", statistics),
    number!("before", before, 0, 1000),
    number!("after", after, 0, 1000),
    number!("limit", limit, 1, 10000),
    Field {
        key: "mode",
        read: |config, value, name, problems| {
            let mode = match value.as_str() {
                Some("locatedLines") => ExtractMode::LocatedLines,
                Some("fileName") => ExtractMode::FileName,
                Some("lines") => ExtractMode::Lines,
                Some("matches") => ExtractMode::Matches,
                _ => return invalid(name, problems),
            };
            rules(config).mode = mode;
        },
        write: |config| {
            Some(Json::String(
                match config.extract.as_ref()?.mode {
                    ExtractMode::LocatedLines => "locatedLines",
                    ExtractMode::FileName => "fileName",
                    ExtractMode::Lines => "lines",
                    ExtractMode::Matches => "matches",
                }
                .into(),
            ))
        },
    },
    Field {
        key: "separator",
        read: |config, value, name, problems| {
            if let Some(value) = value.as_str() {
                rules(config).separator = value.into();
            } else {
                invalid(name, problems);
            }
        },
        write: |config| Some(Json::String(config.extract.as_ref()?.separator.clone())),
    },
    Field {
        key: "csv",
        read: |config, value, name, problems| {
            rules(config).csv = match value.as_str() {
                Some("comma") => ExtractCsv::Comma,
                Some("tab") => ExtractCsv::Tab,
                Some("semicolon") => ExtractCsv::Semicolon,
                _ => return invalid(name, problems),
            };
        },
        write: |config| {
            Some(Json::String(
                match config.extract.as_ref()?.csv {
                    ExtractCsv::Comma => "comma",
                    ExtractCsv::Tab => "tab",
                    ExtractCsv::Semicolon => "semicolon",
                }
                .into(),
            ))
        },
    },
    Field {
        key: "ignored",
        read: |config, value, name, problems| {
            let Json::Array(values) = value else {
                return invalid(name, problems);
            };
            let mut ignored = Vec::new();
            for value in values {
                let Some(value) = value.as_str().filter(|value| !value.is_empty()) else {
                    return invalid(name, problems);
                };
                if !ignored.iter().any(|item| item == value) {
                    ignored.push(value.to_owned());
                }
            }
            rules(config).ignored = ignored;
        },
        write: |config| {
            Some(Json::Array(
                config
                    .extract
                    .as_ref()?
                    .ignored
                    .iter()
                    .cloned()
                    .map(Json::String)
                    .collect(),
            ))
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_round_trip() {
        assert_eq!(Config::default().extract, None);
        let rules = ExtractRules {
            output_panel: true,
            mode: ExtractMode::Matches,
            before: 4,
            after: 7,
            separator: "\\n".into(),
            statistics: true,
            limit: 17,
            csv: ExtractCsv::Tab,
            ignored: vec![" CAT ".into(), "Σ".into()],
        };
        let config = Config {
            extract: Some(rules),
            ..Config::default()
        };
        let (read, problems) = Config::parse(&config.to_json());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(read, config);
    }

    #[test]
    fn rejects_invalid_integers_and_preserves_literal_strings() {
        for value in ["-1", "0.1", "1001", "1e100", "\"2\""] {
            let (_, problems) = Config::parse(&format!(r#"{{"extract":{{"before":{value}}}}}"#));
            assert_eq!(problems.len(), 1, "{value}");
        }
        let (config, problems) =
            Config::parse(r#"{"extract":{"ignored":[" cat ","cat","cat"],"separator":""}}"#);
        assert!(problems.is_empty());
        let rules = config.extract.unwrap();
        assert_eq!(rules.ignored, [" cat ", "cat"]);
        assert_eq!(rules.separator, "");
        assert_eq!(rules.limit, 100);
    }
}
