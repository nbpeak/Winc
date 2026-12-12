use crate::Json;
use std::collections::BTreeMap;

#[doc = "共享底部在会话中记录的功能页。"]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BottomTab {
    #[default]
    #[doc = "终端。"]
    Terminal,
    #[doc = "Git 日志；内容不跨启动恢复。"]
    Git,
    #[doc = "提取结果；内容不跨启动恢复。"]
    Extract,
    #[doc = "大纲。"]
    Outline,
    #[doc = "搜索结果。"]
    Search,
    #[doc = "不跨启动恢复的临时结果页。"]
    Temporary,
    #[doc = "书签。"]
    Bookmarks,
}

impl BottomTab {
    fn key(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Git => "git",
            Self::Extract => "extract",
            Self::Outline => "outline",
            Self::Search => "search",
            Self::Bookmarks => "bookmarks",
            Self::Temporary => "temporary",
        }
    }
    fn read(value: &str) -> Option<Self> {
        [
            Self::Terminal,
            Self::Git,
            Self::Extract,
            Self::Outline,
            Self::Search,
            Self::Bookmarks,
            Self::Temporary,
        ]
        .into_iter()
        .find(|tab| tab.key() == value)
    }
}

#[doc = "共享底部唯一的会话布局；业务内容分别保存在终端和辅助栏的记录中。"]
#[derive(Debug, Clone, PartialEq)]
pub struct BottomSession {
    #[doc = "底部是否展开。"]
    pub open: bool,
    #[doc = "正常状态的高度，逻辑像素。"]
    pub height: f32,
    #[doc = "是否覆盖整个工作区。"]
    pub maximized: bool,
    #[doc = "上一次选择的功能页。"]
    pub selected: BottomTab,
}

impl Default for BottomSession {
    fn default() -> Self {
        Self {
            open: false,
            height: 300.0,
            maximized: false,
            selected: BottomTab::Terminal,
        }
    }
}

pub(super) fn bottom_json(bottom: &BottomSession) -> Json {
    Json::object(vec![
        ("open", Json::Bool(bottom.open)),
        ("height", Json::Number(f64::from(bottom.height))),
        ("maximized", Json::Bool(bottom.maximized)),
        ("selected", Json::String(bottom.selected.key().into())),
    ])
}

pub(super) fn read_bottom(session: &BTreeMap<String, Json>) -> Option<BottomSession> {
    let values = session.get("bottomPanel")?.as_object()?;
    let flag = |key| values.get(key).and_then(Json::as_bool) == Some(true);
    let height = values
        .get("height")
        .and_then(Json::as_number)
        .filter(|height| height.is_finite() && (64.0..=16384.0).contains(height))
        .unwrap_or(300.0) as f32;
    let selected = values
        .get("selected")
        .and_then(Json::as_str)
        .and_then(BottomTab::read)
        .unwrap_or_default();
    Some(BottomSession {
        open: flag("open"),
        height,
        maximized: flag("maximized"),
        selected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, State, TerminalSession};

    #[test]
    fn new_bottom_is_the_only_saved_source_of_bottom_geometry() {
        let mut state = State::default();
        state.set_session(Session {
            folder: "/tmp/共享底部".into(),
            bottom: Some(BottomSession {
                open: true,
                height: 410.0,
                maximized: true,
                selected: BottomTab::Search,
            }),
            terminal: Some(TerminalSession {
                tabs: vec!["/tmp".into()],
                ..Default::default()
            }),
            ..Default::default()
        });
        let text = state.to_json();
        assert_eq!(text.matches("\"height\"").count(), 1);
        assert!(text.contains("bottomPanel"));
        assert_eq!(State::parse(&text), state);
    }

    #[test]
    fn invalid_new_fields_keep_safe_defaults() {
        let json = Json::parse(r#"{"bottomPanel":{"height":-1,"selected":"unknown","open":true}}"#)
            .unwrap();
        let bottom = read_bottom(json.as_object().unwrap()).unwrap();
        assert_eq!(bottom.height, 300.0);
        assert_eq!(bottom.selected, BottomTab::Terminal);
        assert!(bottom.open);
    }
}
