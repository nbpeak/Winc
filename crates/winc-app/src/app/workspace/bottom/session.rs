use super::*;
use crate::app::editor::definition::PlacesKind;
use winc_config::{AuxKind, BottomSession, BottomTab, Session};

impl Page {
    fn saved(self) -> BottomTab {
        match self {
            Self::Terminal => BottomTab::Terminal,
            Self::Git => BottomTab::Git,
            Self::Extract => BottomTab::Extract,
            Self::Aux(AuxTab::Outline) => BottomTab::Outline,
            Self::Aux(AuxTab::Result(None)) => BottomTab::Search,
            Self::Aux(AuxTab::Result(Some(PlacesKind::Bookmarks))) => BottomTab::Bookmarks,
            Self::Aux(AuxTab::Result(Some(_))) => BottomTab::Temporary,
        }
    }
    fn restored(saved: BottomTab) -> Option<Self> {
        Some(match saved {
            BottomTab::Terminal => Self::Terminal,
            BottomTab::Git => Self::Git,
            BottomTab::Extract => Self::Extract,
            BottomTab::Outline => Self::Aux(AuxTab::Outline),
            BottomTab::Search => Self::Aux(AuxTab::Result(None)),
            BottomTab::Bookmarks => Self::Aux(AuxTab::Result(Some(PlacesKind::Bookmarks))),
            BottomTab::Temporary => return None,
        })
    }
}

impl App {
    pub(in crate::app) fn bottom_session(&self) -> BottomSession {
        BottomSession {
            open: self.terminal.primary.open,
            height: self.terminal.height,
            maximized: self.terminal.primary.maximized,
            selected: self.bottom_selected().saved(),
        }
    }

    pub(in crate::app) fn restore_bottom_session(&mut self, session: Option<&Session>) {
        self.terminal.panels.history.clear();
        let saved = session.and_then(|session| session.bottom.as_ref());
        let candidate = if let Some(saved) = saved {
            self.terminal.height = saved.height;
            self.terminal.primary.open = saved.open;
            self.terminal.primary.maximized = saved.maximized;
            Page::restored(saved.selected)
        } else {
            let aux = session
                .and_then(|session| session.aux.as_ref())
                .and_then(|aux| aux.bottom.shown);
            Some(match aux {
                Some(AuxKind::Outline) => Page::Aux(AuxTab::Outline),
                Some(AuxKind::Search) => Page::Aux(AuxTab::Result(None)),
                Some(AuxKind::Bookmarks) => Page::Aux(AuxTab::Result(Some(PlacesKind::Bookmarks))),
                None => Page::Terminal,
            })
        };
        let selected = candidate
            .filter(|page| self.bottom_has_content(*page))
            .or_else(|| {
                self.bottom_pages()
                    .into_iter()
                    .find(|page| self.bottom_has_content(*page))
            });
        self.terminal.panels.selected = selected.unwrap_or_default();
        if selected.is_none() {
            self.terminal.primary.open = false;
        }
        match selected {
            Some(Page::Aux(AuxTab::Outline)) => self.panels.outline.in_panel = true,
            Some(Page::Aux(AuxTab::Result(tab))) => {
                self.show_restored_result(tab);
                self.search_dialog.in_panel = true;
            }
            _ => (),
        }
        self.terminal.primary.motion = None;
        self.terminal.primary.grow = None;
        self.relayout();
        if self.bottom_shown(Page::Terminal) {
            self.start_terminal();
        }
    }
}
