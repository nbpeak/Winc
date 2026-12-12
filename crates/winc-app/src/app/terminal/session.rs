use super::*;
use winc_editor::DocumentId;

#[derive(Clone)]
struct SavedShell {
    cwd: PathBuf,
    name: String,
    shell: Option<String>,
    output: String,
}

impl App {
    pub(in crate::app) fn terminal_session_with_tabs(
        &self,
        _slots: &[(DocumentId, usize)],
    ) -> Option<TerminalSession> {
        let terminal = &self.terminal;
        let mut columns: Vec<Vec<SavedShell>> = vec![Vec::new(); terminal.group_count()];
        let focused = terminal.tab().map(|tab| tab.id);
        let mut active = None;
        for (group, column) in columns.iter_mut().enumerate() {
            for tab in terminal
                .group_tabs(group)
                .iter()
                .flat_map(TermTab::split_order)
                .filter(|tab| tab.run.is_none())
            {
                if Some(tab.id) == focused {
                    active = Some((group, column.len()));
                }
                column.push(SavedShell {
                    cwd: bytes_path(&tab.cwd),
                    name: tab.name.clone(),
                    shell: tab.shell.clone(),
                    output: tab.output.clone().unwrap_or_default(),
                });
            }
        }
        for (index, cwd) in terminal.want.iter().enumerate() {
            let group = terminal
                .want_groups
                .get(index)
                .copied()
                .unwrap_or(terminal.group_at);
            if let Some(column) = columns.get_mut(group) {
                column.push(SavedShell {
                    cwd: bytes_path(cwd),
                    name: terminal.want_names.get(index).cloned().unwrap_or_default(),
                    shell: terminal.want_shells.get(index).cloned().flatten(),
                    output: terminal
                        .want_outputs
                        .get(index)
                        .cloned()
                        .unwrap_or_default(),
                });
            }
        }
        let active = active.map_or(0, |(group, index)| {
            columns[..group].iter().map(Vec::len).sum::<usize>() + index
        });
        let groups: Vec<TerminalGroup> = columns
            .iter()
            .enumerate()
            .filter(|(_, column)| !column.is_empty())
            .map(|(group, column)| TerminalGroup {
                tabs: column.len(),
                share: terminal.groups.get(group).map_or(1.0, |group| group.share),
                other_dock: false,
                editor: None,
            })
            .collect();
        let all: Vec<_> = columns.into_iter().flatten().collect();
        let saving = self.terminal_outputs_dir().is_some();
        (!all.is_empty()).then(|| TerminalSession {
            active: terminal.want_active.unwrap_or(active),
            tabs: all.iter().map(|shell| shell.cwd.clone()).collect(),
            names: all.iter().map(|shell| shell.name.clone()).collect(),
            shells: all
                .iter()
                .map(|shell| shell.shell.clone().unwrap_or_default())
                .collect(),
            outputs: all
                .iter()
                .filter(|_| saving)
                .map(|shell| shell.output.clone())
                .collect(),
            groups: if groups.len() > 1 { groups } else { Vec::new() },
            ..TerminalSession::default()
        })
    }

    pub(in crate::app) fn restore_terminal(&mut self, session: &TerminalSession) {
        if !self.terminal_enabled()
            || self.terminal.tab_count() > 0
            || !self.terminal.want.is_empty()
        {
            return;
        }
        let root = self.editor.root().map(PathBuf::from);
        let dirs: Vec<PathBuf> = session
            .tabs
            .iter()
            .map(|dir| match &root {
                Some(root) => helper::terminal_path(root, dir.clone()),
                None => dir.clone(),
            })
            .collect();
        let legacy_right = session
            .right
            .unwrap_or(self.config.terminal_right == Some(true));
        let had_bottom = if session.groups.is_empty() {
            !legacy_right
        } else {
            session
                .groups
                .iter()
                .any(|group| group.editor.is_none() && group.other_dock == legacy_right)
        };
        let terminal = &mut self.terminal;
        terminal.want = dirs.iter().map(|path| os_bytes(path.as_os_str())).collect();
        terminal.want_names.clone_from(&session.names);
        terminal.want_outputs.clone_from(&session.outputs);
        terminal.want_shells = session
            .shells
            .iter()
            .zip(&dirs)
            .map(|(command, dir)| {
                Some(command.clone()).filter(|command| {
                    !command.is_empty()
                        && (winc_backend::locate(dir).is_some() || shells::still_usable(command))
                })
            })
            .collect();
        terminal.want_active = Some(session.active.min(session.tabs.len().saturating_sub(1)));
        terminal.groups.clear();
        terminal.group_at = 0;
        terminal.panel_at = 0;
        terminal.want_groups.clear();
        if session.groups.len() > 1 {
            for (index, group) in session.groups.iter().enumerate() {
                terminal.groups.push(groups::TermGroup::empty(group.share));
                terminal
                    .want_groups
                    .extend(std::iter::repeat_n(index, group.tabs));
            }
        }
        terminal.want_groups.resize(terminal.want.len(), 0);
        terminal.height = if had_bottom && session.height > 0.0 {
            session.height
        } else {
            DEFAULT_HEIGHT
        };
        terminal.primary.open = session.open
            || session.other_open
            || session
                .groups
                .iter()
                .any(|group| group.editor.is_some_and(|editor| editor.active));
        terminal.primary.maximized = session.maximized || session.other_maximized;
        terminal.primary.motion = None;
        terminal.primary.grow = None;
    }

    pub(in crate::app) fn restore_terminal_for_window(&mut self) {
        if self.frame.bench.silent() || self.restoring_tabs() {
            return;
        }
        let session = self.current_session();
        if let Some(terminal) = session.and_then(|session| session.terminal.clone()) {
            self.restore_terminal(&terminal);
        }
    }
}

#[cfg(test)]
mod tests;
