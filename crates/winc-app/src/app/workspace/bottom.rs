mod session;

use cpui_render::Rect;

use crate::app::terminal::{Dock, DockState};
use crate::app::{App, AuxTab, Focus};
use crate::theme::{ISLAND_GAP, ISLAND_MARGIN};

pub(crate) const DEFAULT_HEIGHT: f32 = 300.0;
pub(crate) const MIN_HEIGHT: f32 = 200.0;
pub(crate) const HEADER: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Page {
    #[default]
    Terminal,
    Git,
    Extract,
    Aux(AuxTab),
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Self::Terminal => winc_i18n::t!("workspace-bottom-terminal"),
            Self::Git => winc_i18n::t!("workspace-bottom-git"),
            Self::Extract => winc_i18n::t!("workspace-bottom-extract"),
            Self::Aux(AuxTab::Outline) => winc_i18n::t!("workspace-outline-title"),
            Self::Aux(AuxTab::Result(None)) => winc_i18n::t!("workspace-search-dock-tab"),
            Self::Aux(AuxTab::Result(Some(kind))) => kind.title(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Page(Page),
    Pages,
    Close(Page),
    Maximize,
    Hide,
}

pub(crate) struct PanelState {
    pub primary: DockState,
    pub other: DockState,
    pub height: f32,
    pub width: f32,
    pub selected: Page,
    pub history: Vec<Page>,
    pub card: Rect,
    pub divider: Rect,
    pub hits: Vec<(Rect, Hit)>,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            primary: DockState::default(),
            other: DockState::default(),
            height: DEFAULT_HEIGHT,
            width: 0.0,
            selected: Page::Terminal,
            history: Vec::new(),
            card: Rect::default(),
            divider: Rect::default(),
            hits: Vec::new(),
        }
    }
}

impl App {
    pub(crate) fn bottom_selected(&self) -> Page {
        self.terminal.panels.selected
    }

    pub(crate) fn bottom_shown(&self, page: Page) -> bool {
        self.terminal.primary.open && self.bottom_selected() == page
    }

    pub(crate) fn bottom_pages(&self) -> Vec<Page> {
        let mut pages = Vec::new();
        if self.terminal_enabled() {
            pages.push(Page::Terminal);
        }
        if self.git.panel.docked && !self.git.panel.docs.is_empty() {
            pages.push(Page::Git);
        }
        pages.extend(self.aux_tabs_in(Dock::Primary).into_iter().map(Page::Aux));
        if self.bars.extract.last.is_some()
            || self
                .bars
                .extract
                .job
                .as_ref()
                .is_some_and(|job| job.rules.output_panel)
        {
            pages.push(Page::Extract);
        }
        pages
    }

    pub(crate) fn bottom_has_content(&self, page: Page) -> bool {
        match page {
            Page::Terminal => {
                self.terminal_enabled()
                    && (self.terminal.dock_has_tabs(Dock::Primary)
                        || self.terminal.error.is_some()
                        || !self.terminal_filters.panes.is_empty())
            }
            _ => self.bottom_pages().contains(&page),
        }
    }

    pub(crate) fn focus_in_bottom(&self) -> bool {
        match self.focus {
            Focus::Terminal
            | Focus::TerminalFind
            | Focus::TerminalRename
            | Focus::TerminalResults => !self.terminal_in_editor(),
            Focus::ExtractOutput => true,
            Focus::GitPanel | Focus::LogFilter | Focus::LogBranchSearch => self.git.panel.docked,
            Focus::Outline => self.outline_docked() && !self.aux_tab_right(AuxTab::Outline),
            _ => self.focus_in_docked_search() && !self.result_tab_right(self.search_dialog.pinned),
        }
    }

    pub(in crate::app) fn select_bottom(&mut self, page: Page, focus: bool) {
        let old = self.bottom_selected();
        if old != page {
            if matches!(
                self.pointer.drag,
                crate::app::Drag::ExtractText | crate::app::Drag::ExtractScroll { .. }
            ) {
                self.pointer.drag = crate::app::Drag::None;
            }
            if old == Page::Terminal {
                self.blur_terminal_tab();
            }
            if self.focus_in_bottom() {
                self.focus = Focus::Editor;
            }
            self.finish_terminal_rename(true);
            self.terminal.find = None;
            self.ime.field_preedit.clear();
            let panels = &mut self.terminal.panels;
            panels
                .history
                .retain(|entry| *entry != old && *entry != page);
            panels.history.push(old);
            panels.selected = page;
        }
        if !matches!(page, Page::Aux(AuxTab::Outline))
            && self.aux_tab_dock(AuxTab::Outline) == Dock::Primary
        {
            self.panels.outline.in_panel = false;
        }
        if !matches!(page, Page::Aux(AuxTab::Result(_)))
            && self.aux_tab_dock(AuxTab::Result(self.search_dialog.pinned)) == Dock::Primary
        {
            self.search_dialog.in_panel = false;
        }
        self.set_dock_open(Dock::Primary, true);
        if focus {
            match page {
                Page::Terminal => {
                    self.focus = if self.terminal_filter_shown() {
                        Focus::TerminalResults
                    } else {
                        Focus::Terminal
                    }
                }
                Page::Git => self.focus = Focus::GitPanel,
                Page::Aux(AuxTab::Outline) => self.focus = Focus::Outline,
                Page::Aux(AuxTab::Result(_)) => self.focus = Focus::SearchDock,
                Page::Extract => self.focus = Focus::ExtractOutput,
            }
        }
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn hide_bottom(&mut self) {
        if matches!(
            self.pointer.drag,
            crate::app::Drag::ExtractText | crate::app::Drag::ExtractScroll { .. }
        ) {
            self.pointer.drag = crate::app::Drag::None;
        }
        if self.focus_in_bottom() {
            self.focus = Focus::Editor;
        }
        self.ime.field_preedit.clear();
        self.set_dock_open(Dock::Primary, false);
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn after_bottom_page_closed(&mut self, page: Page) {
        if self.bottom_selected() != page || self.bottom_has_content(page) {
            return;
        }
        let next = self
            .terminal
            .panels
            .history
            .iter()
            .rev()
            .copied()
            .find(|page| self.bottom_has_content(*page))
            .or_else(|| {
                self.bottom_pages()
                    .into_iter()
                    .find(|page| self.bottom_has_content(*page))
            });
        if let Some(next) = next {
            if self.terminal.primary.open {
                let focus = self.focus;
                let in_bottom = self.focus_in_bottom();
                self.activate_bottom(next);
                if !in_bottom {
                    self.focus = focus;
                }
            } else {
                self.terminal.panels.selected = next;
            }
        } else {
            self.hide_bottom();
        }
    }

    pub(in crate::app) fn activate_bottom(&mut self, page: Page) {
        match page {
            Page::Terminal => self.open_bottom_terminal(),
            Page::Git => {
                self.select_bottom(page, true);
                self.sync_log_filter();
            }
            Page::Aux(tab) => self.show_aux_tab(tab),
            Page::Extract => self.select_bottom(page, true),
        }
    }

    pub(in crate::app) fn toggle_bottom(&mut self) {
        if self.terminal.primary.open {
            self.hide_bottom();
        } else {
            let page = self.bottom_selected();
            if self.bottom_pages().contains(&page) {
                self.activate_bottom(page);
            } else if let Some(page) = self.bottom_pages().into_iter().next() {
                self.activate_bottom(page);
            }
        }
    }

    pub(in crate::app) fn reset_bottom_height(&mut self) {
        self.terminal.height = DEFAULT_HEIGHT;
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn toggle_bottom_maximized(&mut self) {
        self.terminal.primary.maximized = !self.terminal.primary.maximized;
        self.terminal.primary.grow = None;
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn press_bottom(&mut self, hit: Hit) {
        match hit {
            Hit::Page(Page::Aux(tab)) => {
                self.activate_bottom(Page::Aux(tab));
                self.pointer.drag = crate::app::Drag::AuxTab {
                    tab,
                    from: self.pointer.mouse,
                    moving: false,
                };
            }
            Hit::Page(page) => self.activate_bottom(page),
            Hit::Pages => self.open_context_menu(
                crate::app::input::context_menu::MenuTarget::BottomPages,
                (
                    self.terminal.panels.card.x,
                    self.terminal.panels.card.y + HEADER,
                ),
            ),
            Hit::Hide => self.hide_bottom(),
            Hit::Maximize => self.toggle_bottom_maximized(),
            Hit::Close(Page::Aux(tab)) => self.close_aux_tab(tab),
            Hit::Close(Page::Git) => {
                self.close_panel_logs();
                self.after_bottom_page_closed(Page::Git);
            }
            Hit::Close(Page::Extract) => self.close_extract_output(),
            Hit::Close(Page::Terminal) => (),
        }
    }

    pub(crate) fn bottom_body(&self) -> Rect {
        let card = self.terminal.panels.card;
        Rect::new(
            card.x,
            card.y + HEADER.min(card.h),
            card.w,
            (card.h - HEADER).max(0.0),
        )
    }

    pub(in crate::app) fn place_bottom(&mut self) {
        self.terminal.panels.card = Rect::default();
        self.terminal.panels.divider = Rect::default();
        self.terminal.panels.hits.clear();
        self.layout.git_panel = Rect::default();
        self.layout.git_divider = Rect::default();
        self.layout.terminal = Rect::default();
        self.layout.terminal_divider = Rect::default();
        let (share, _) = self.dock_shown(Dock::Primary);
        if share <= 0.0 {
            return;
        }
        let full = self.terminal.primary.maximized;
        let requested = self.terminal.height;
        let layout = &mut self.layout;
        let bottom = layout.editor.bottom();
        let top = layout.top_bar.bottom();
        let room = (bottom - top).max(0.0);
        let minimum_editor = crate::app::terminal::EDITOR_MIN.min((room - HEADER * 2.0).max(0.0));
        let maximum = (room - minimum_editor - ISLAND_GAP)
            .max(HEADER * 2.0)
            .min(room);
        let height = if full {
            room
        } else {
            requested.max(MIN_HEIGHT.min(maximum)).min(maximum)
        };
        let cut = ((height + if full { 0.0 } else { ISLAND_GAP }) * share).round();
        let left = ISLAND_MARGIN;
        let width = (layout.window.w - ISLAND_MARGIN * 2.0).max(0.0);
        let y = bottom - cut + if full { 0.0 } else { ISLAND_GAP };
        let card = Rect::new(left, y, width, height);
        if full {
            for rect in [
                &mut layout.editor,
                &mut layout.gutter,
                &mut layout.text,
                &mut layout.tabs,
                &mut layout.sidebar,
                &mut layout.tree,
                &mut layout.splitter,
            ] {
                rect.w = 0.0;
            }
        } else {
            for rect in [
                &mut layout.editor,
                &mut layout.gutter,
                &mut layout.text,
                &mut layout.sidebar,
                &mut layout.tree,
                &mut layout.splitter,
            ] {
                rect.h = (rect.h - cut).max(0.0);
            }
        }
        let divider = if !full && share >= 1.0 {
            Rect::new(left, y - ISLAND_GAP, width, ISLAND_GAP)
        } else {
            Rect::default()
        };
        self.terminal.panels.card = card;
        self.terminal.panels.divider = divider;
        self.layout.terminal_divider = divider;
        if full {
            self.layout.search = Rect::default();
        }
        let body = self.bottom_body();
        match self.bottom_selected() {
            Page::Git => self.layout.git_panel = body,
            Page::Terminal | Page::Aux(_) => self.layout.terminal = body,
            Page::Extract => (),
        }
    }
}
