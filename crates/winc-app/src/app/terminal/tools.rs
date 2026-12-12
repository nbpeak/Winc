use super::{App, Focus};
use winc_pty::protocol::Modes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    Find,
    Clear,
    Wrap,
    LineNumbers,
    Filter,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Find => winc_i18n::t!("terminal-find-placeholder"),
            Self::Clear => winc_i18n::t!("terminal-tool-clear"),
            Self::Wrap => winc_i18n::t!("terminal-tool-wrap"),
            Self::LineNumbers => winc_i18n::t!("terminal-tool-line-numbers"),
            Self::Filter => winc_i18n::t!("terminal-tool-filter"),
        }
    }
}

impl App {
    pub(crate) fn terminal_tool_enabled(&self, tool: Tool) -> bool {
        if self.terminal_filter_shown() {
            return false;
        }
        let Some(tab) = self.terminal.tab() else {
            return false;
        };
        match tool {
            Tool::Filter => self.terminal_filter_keyword().is_some(),
            Tool::Clear => tab.ended.is_none() && !self.terminal.crashed,
            Tool::Wrap => {
                tab.reading.line_numbers
                    && !tab.modes.has(Modes::ALT_SCREEN)
                    && !tab.reading.interactive
            }
            _ => true,
        }
    }

    pub(in crate::app) fn press_terminal_tool(&mut self, tool: Tool) {
        if !self.terminal_tool_enabled(tool) {
            return;
        }
        self.focus = Focus::Terminal;
        match tool {
            Tool::Find if self.terminal_find_bar().is_some() => self.close_terminal_find(),
            Tool::Find => self.open_terminal_find(),
            Tool::Clear => self.clear_terminal(),
            Tool::Wrap => {
                if let Some(tab) = self.terminal.tab_mut() {
                    tab.toggle_output_wrap();
                }
                self.fetch_terminal_history();
            }
            Tool::LineNumbers => {
                if let Some(tab) = self.terminal.tab_mut() {
                    tab.toggle_line_numbers();
                }
                self.fetch_terminal_history();
            }
            Tool::Filter => self.open_terminal_filter(),
        }
        self.request_redraw();
    }
}
