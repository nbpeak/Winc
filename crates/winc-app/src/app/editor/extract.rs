use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use winc_config::{ExtractCsv, ExtractMode, ExtractRules};
use winc_editor::{DocumentId, extract};
use winc_i18n::t;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::input::context_menu::MenuTarget;
use crate::layout::SearchParts;

mod draft;
mod output;
mod text;
pub(crate) use draft::{Draft, Part};
pub(crate) use output::OutputHit;
pub(crate) use text::{Row, TextView};

#[derive(Default)]
pub(crate) struct State {
    pub draft: Option<Draft>,
    pub button_focus: Option<bool>,
    pub action_width: f32,
    pub job: Option<Job>,
    pub last: Option<Completed>,
    serial: u64,
}

pub(crate) struct Job {
    pub source: DocumentId,
    pub revision: u64,
    pub ending: winc_core::LineEnding,
    pub name: String,
    pub rules: ExtractRules,
    pub query: String,
    pub options: extract::Options,
    pub cancelled: Arc<AtomicBool>,
    pub progress: Arc<AtomicUsize>,
    workspace: Option<PathBuf>,
    receiver: mpsc::Receiver<Result<(extract::ResultText, TextView), extract::Error>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct Completed {
    pub source: DocumentId,
    pub revision: u64,
    pub ending: winc_core::LineEnding,
    pub name: String,
    pub rules: ExtractRules,
    pub query: String,
    pub options: extract::Options,
    pub result: extract::ResultText,
    pub view: TextView,
    pub changed: bool,
}

impl Completed {
    pub fn summary(&self) -> String {
        let options = [
            self.options
                .case_sensitive
                .then_some(t!("workspace-find-match-case")),
            self.options
                .whole_word
                .then_some(t!("workspace-find-whole-word")),
            self.options.regex.then_some(t!("workspace-find-use-regex")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("、");
        t!(
            "editor-extract-complete",
            name = self.name.as_str(),
            query = self.query.as_str(),
            options = options.as_str(),
            matches = self.result.matches,
            records = self.result.records,
            empty = self.result.empty_matches
        )
    }
}

impl App {
    pub(crate) fn search_parts(&self) -> SearchParts {
        SearchParts::new(
            self.layout.search,
            self.bars.extract.action_width,
            self.bars.find.replace_open,
            self.bars.extract.job.is_some() || !self.can_extract(),
        )
    }

    pub(crate) fn extract_menu_open(&self) -> bool {
        self.overlays
            .context_menu
            .as_ref()
            .is_some_and(|menu| matches!(menu.target, MenuTarget::Extract(0)))
    }

    pub(crate) fn can_extract(&self) -> bool {
        !self.diff_active()
            && !self.combined_active()
            && !self.markdown_focused()
            && !self.markdown_live()
            && !self.preview.table_layout.focused
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.edits_text() && doc.reading.is_none() && doc.diff.is_none())
    }

    pub(in crate::app) fn start_extract(&mut self) {
        if self.bars.extract.job.is_some() || self.bars.search.query.is_empty() {
            return;
        }
        if !self.can_extract() {
            self.flash(t!("editor-extract-source-only"));
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        let content = match extract::snapshot(doc.text()) {
            Ok(content) => content,
            Err(error) => {
                self.flash(extract_error(&error));
                return;
            }
        };
        let source = doc.id;
        let revision = doc.revision;
        let name = doc.name().into_owned();
        let ending = doc.line_ending;
        let rules = self.config.extract.clone().unwrap_or_default();
        let query = self.bars.find.input.text().to_owned();
        let options = extract::Options {
            case_sensitive: self.bars.search.case_sensitive,
            whole_word: self.bars.search.whole_word,
            regex: self.bars.search.regex,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let (sender, receiver) = mpsc::channel();
        self.bars.extract.job = Some(Job {
            source,
            revision,
            ending,
            name: name.clone(),
            rules: rules.clone(),
            query: query.clone(),
            options,
            cancelled: Arc::clone(&cancelled),
            progress: Arc::clone(&progress),
            workspace: self
                .editor
                .workspace
                .as_ref()
                .map(|workspace| workspace.root.clone()),
            receiver,
        });
        let blocking = content.is_large();
        let work = move || {
            let result = extract::Request {
                content: &content,
                name: &name,
                query: &query,
                options,
                rules: &rules,
                ending,
                limits: extract::Limits::default(),
                cancelled: &cancelled,
                progress: &progress,
            }
            .run()
            .map(|result| {
                let view = if rules.output_panel {
                    TextView::new(&result.text)
                } else {
                    TextView::default()
                };
                (result, view)
            });
            let _ = sender.send(result);
        };
        if blocking {
            winc_editor::background::spawn_blocking(work);
        } else {
            winc_editor::background::spawn(work);
        }
        if self
            .bars
            .extract
            .job
            .as_ref()
            .is_some_and(|job| job.rules.output_panel)
        {
            self.select_bottom(crate::app::workspace::bottom::Page::Extract, false);
        }
        self.request_redraw();
    }

    pub(in crate::app) fn cancel_extract(&mut self) {
        self.bars.extract.job = None;
        self.after_bottom_page_closed(crate::app::workspace::bottom::Page::Extract);
        self.flash(t!("editor-extract-cancelled"));
        self.request_redraw();
    }

    pub(in crate::app) fn extract_tick(&mut self, now: Instant) -> Option<Instant> {
        let job = self.bars.extract.job.as_ref()?;
        if self.editor.index_of(job.source).is_none()
            || self
                .editor
                .workspace
                .as_ref()
                .map(|workspace| &workspace.root)
                != job.workspace.as_ref()
        {
            self.bars.extract.job = None;
            self.after_bottom_page_closed(crate::app::workspace::bottom::Page::Extract);
            return None;
        }
        let result = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                self.request_redraw();
                return Some(now + Duration::from_millis(50));
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(extract::Error::Read(
                t!("editor-extract-worker-ended").into(),
            )),
        };
        let job = self.bars.extract.job.take()?;
        match result {
            Ok((result, _)) if result.matches == 0 => self.flash(t!("workspace-find-no-results")),
            Ok((result, view)) => {
                let changed = self
                    .editor
                    .index_of(job.source)
                    .is_some_and(|index| self.editor.documents[index].revision != job.revision);
                let completed = Completed {
                    source: job.source,
                    revision: job.revision,
                    ending: job.ending,
                    name: job.name.clone(),
                    rules: job.rules.clone(),
                    query: job.query.clone(),
                    options: job.options,
                    result,
                    view,
                    changed,
                };
                let mut summary = completed.summary();
                if changed {
                    summary.push_str(" · ");
                    summary.push_str(t!("editor-extract-source-changed"));
                }
                if completed.rules.output_panel {
                    self.bars.extract.last = Some(completed);
                    if self.bars.extract.draft.is_none()
                        && !self.settings.open
                        && self.overlays.form_dialog.is_none()
                        && !self.modal_open()
                    {
                        self.select_bottom(crate::app::workspace::bottom::Page::Extract, false);
                    }
                } else {
                    self.open_extract_document(&completed);
                }
                self.flash(summary);
            }
            Err(extract::Error::Cancelled) => (),
            Err(error) => self.flash(extract_error(&error)),
        }
        self.after_bottom_page_closed(crate::app::workspace::bottom::Page::Extract);
        self.request_redraw();
        None
    }

    pub(in crate::app) fn open_extract_document(&mut self, completed: &Completed) {
        self.bars.extract.serial += 1;
        let mut title = t!(
            "editor-extract-result-title",
            number = self.bars.extract.serial,
            name = completed.name.as_str()
        );
        if completed.changed
            || self
                .editor
                .document(completed.source)
                .is_none_or(|doc| doc.revision != completed.revision)
        {
            title.push_str(" · ");
            title.push_str(t!("editor-extract-source-changed"));
        }
        self.make_room_for_editor();
        let index = self.editor.new_untitled();
        let doc = &mut self.editor.documents[index];
        doc.line_ending = completed.ending;
        doc.untitled_name = Some(title);
        doc.execute(
            winc_editor::Command::Insert(completed.result.text.clone()),
            1,
            4,
        );
        doc.selection = winc_core::Selection::point(0);
        if self.bars.extract.draft.is_none()
            && !self.settings.open
            && self.overlays.form_dialog.is_none()
        {
            self.focus = Focus::Editor;
        }
        self.relayout();
        self.request_redraw();
    }

    pub(in crate::app) fn extract_menu(&mut self, group: u8, rect: Rect) {
        self.open_context_menu(MenuTarget::Extract(group), (rect.x, rect.bottom()));
    }

    pub(in crate::app) fn extract_command(&mut self, command: MenuCommand) {
        let MenuCommand::Extract(choice) = command else {
            return;
        };
        if choice >= 20 {
            self.run_extract_output(choice);
            return;
        }
        if choice == 0 {
            self.bars.extract.draft =
                Some(Draft::new(self.config.extract.clone().unwrap_or_default()));
            self.focus = Focus::Dialog;
            self.ime.field_preedit.clear();
        } else if let Some(draft) = &mut self.bars.extract.draft {
            match choice {
                1 => draft.rules.mode = ExtractMode::LocatedLines,
                2 => draft.rules.mode = ExtractMode::FileName,
                3 => draft.rules.mode = ExtractMode::Lines,
                4 => draft.rules.mode = ExtractMode::Matches,
                5 => draft.rules.csv = ExtractCsv::Comma,
                6 => draft.rules.csv = ExtractCsv::Tab,
                7 => draft.rules.csv = ExtractCsv::Semicolon,
                _ => (),
            }
        }
        self.request_redraw();
    }

    pub(in crate::app) fn move_search_focus(&mut self, backwards: bool) {
        let replacing = self.bars.find.replace_open;
        let main = if replacing { 2 } else { 1 };
        let count = main + 2;
        let index = match self.bars.extract.button_focus {
            Some(false) => main,
            Some(true) => main + 1,
            None if self.focus == Focus::Replace && replacing => 1,
            None => 0,
        };
        let next = if backwards {
            (index + count - 1) % count
        } else {
            (index + 1) % count
        };
        self.focus = if next == 1 && replacing {
            Focus::Replace
        } else {
            Focus::Search
        };
        self.bars.extract.button_focus = if next >= main {
            Some(next > main)
        } else {
            None
        };
        self.ime.field_preedit.clear();
        self.request_redraw();
    }

    pub(in crate::app) fn extract_button_key(&mut self, key: &Key) -> bool {
        let Some(arrow) = self
            .bars
            .extract
            .button_focus
            .filter(|_| self.focus == Focus::Search)
        else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Tab) => self.move_search_focus(self.pointer.modifiers.shift_key()),
            Key::Named(NamedKey::Escape) => {
                self.bars.extract.button_focus = None;
                self.close_search();
            }
            Key::Named(NamedKey::ArrowDown) if arrow => {
                self.extract_menu(0, self.search_parts().extract_arrow);
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => {
                if arrow {
                    self.extract_menu(0, self.search_parts().extract_arrow);
                } else if self.bars.extract.job.is_some() {
                    self.cancel_extract();
                } else {
                    self.start_extract();
                }
            }
            _ => (),
        }
        self.request_redraw();
        true
    }
}

pub(crate) fn choice_label(choice: u8) -> &'static str {
    match choice {
        1 => t!("editor-extract-mode-located"),
        2 => t!("editor-extract-mode-file"),
        3 => t!("editor-extract-mode-lines"),
        4 => t!("editor-extract-mode-matches"),
        5 => t!("editor-extract-csv-comma"),
        6 => t!("editor-extract-csv-tab"),
        7 => t!("editor-extract-csv-semicolon"),
        20 => t!("editor-extract-output-copy"),
        21 => t!("editor-extract-output-copy-all"),
        22 => t!("editor-extract-output-document"),
        23 => t!("editor-extract-output-source"),
        24 => t!("editor-extract-output-select-all"),
        25 => t!("editor-extract-cancel"),
        _ => t!("editor-extract-options"),
    }
}

fn extract_error(error: &extract::Error) -> String {
    match error {
        extract::Error::Cancelled => t!("editor-extract-cancelled").into(),
        extract::Error::EmptyQuery => t!("editor-extract-empty-query").into(),
        extract::Error::InvalidRules => t!("editor-extract-invalid-rules").into(),
        extract::Error::Pattern(error) | extract::Error::Read(error) => {
            t!("editor-extract-failed", error = error.as_str())
        }
        extract::Error::Backtracking => t!("editor-extract-backtracking").into(),
        extract::Error::LargeMultiline => t!("editor-extract-large-multiline").into(),
        extract::Error::OverlongLine => t!("editor-extract-overlong-line").into(),
        extract::Error::SourceChanged => t!("editor-extract-original-changed").into(),
        extract::Error::OutputLimit => t!("editor-extract-output-limit").into(),
        extract::Error::WorkingLimit => t!("editor-extract-working-limit").into(),
        extract::Error::DistinctLimit => t!("editor-extract-distinct-limit").into(),
    }
}
