mod backup;
#[cfg(test)]
mod chrome_tests;
mod dialogs;
mod document;
mod editing;
mod editor_chrome;
mod encoding;
mod export;
mod hybrid;
mod hybrid_blocks;
mod hybrid_lines;
mod hybrid_media;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod markdown_tests;
mod menu;
#[cfg(test)]
mod monkey_tests;
mod panes;
mod paths;
#[cfg(test)]
mod selection_tests;
mod settings;
mod shortcuts;
mod sync_scroll;
mod tab;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use self::backup::{Backups, Session};
use self::dialogs::{Modal, PendingAction};
use self::document::{Document, DocumentStats};
use self::editing::TextAction;
use self::encoding::Encoding;
use self::export::ExportFormat;
use self::settings::{Settings, ViewMode};
use self::sync_scroll::{ScrollOwner, SyncScroll};
use self::tab::Tab;
use crate::i18n::{tr, Lang};
use crate::theme::Theme;

const WELCOME_TEXT: &str = include_str!("../../assets/welcome.md");

const SPLIT_SEPARATOR_WIDTH: f32 = 4.0;

pub struct MdWeave {
    settings: Settings,
    tabs: Vec<Tab>,
    active_tab: usize,
    modal: Modal,
    pending: Option<PendingAction>,
    queued_text_action: Option<TextAction>,
    applied_theme: Option<Theme>,
    applied_zoom: f32,
    applied_title: String,
    backups: Backups,
}

impl MdWeave {
    #[must_use]
    pub fn new(cc: &eframe::CreationContext<'_>, open_file: Option<PathBuf>) -> Self {
        crate::fonts::install_cjk_fallback(&cc.egui_ctx);
        crate::fonts::install_bold_family(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let settings = Settings::load(cc.storage);
        let mut app = Self {
            settings,
            tabs: Vec::new(),
            active_tab: 0,
            modal: Modal::None,
            pending: None,
            queued_text_action: None,
            applied_theme: None,
            applied_zoom: 1.0,
            applied_title: String::new(),
            backups: Backups::platform(),
        };

        let recovered = app.restore_session();
        if !recovered {
            for path in std::mem::take(&mut app.settings.open_files) {
                if path.exists() {
                    app.open_path(&path);
                }
            }
            app.active_tab = app
                .settings
                .active_tab
                .min(app.tabs.len().saturating_sub(1));
        }
        if let Some(path) = open_file {
            app.open_path(&path);
        }
        if app.tabs.is_empty() {
            app.add_document(Document::from_text(WELCOME_TEXT));
        }
        app
    }

    fn t(&self, key: &str) -> &'static str {
        tr(self.lang(), key)
    }

    fn lang(&self) -> Lang {
        self.settings.lang.unwrap_or(self.settings.system_lang)
    }

    fn window_title(&self) -> String {
        let name = self.tabs[self.active_tab]
            .document
            .display_name(self.t("status.untitled"));
        let marker = if self.tabs[self.active_tab].document.is_modified() {
            "*"
        } else {
            ""
        };
        format!("{marker}{name} - mdweave")
    }

    fn add_document(&mut self, document: Document) {
        self.tabs.push(Tab::new(document));
        self.active_tab = self.tabs.len() - 1;
    }

    fn activate_tab(&mut self, index: usize) {
        self.active_tab = index;
        self.tabs[index].focus_editor = true;
    }

    fn persist_session(&mut self) {
        self.settings.open_files = self
            .tabs
            .iter()
            .filter_map(|tab| tab.document.path().map(Path::to_path_buf))
            .collect();
        self.settings.active_tab = self.tabs[..self.active_tab]
            .iter()
            .filter(|tab| tab.document.path().is_some())
            .count();
    }

    fn new_document(&mut self) {
        self.add_document(Document::default());
    }

    fn close_tab(&mut self, index: usize) {
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.new_document();
        } else if index < self.active_tab {
            self.active_tab -= 1;
        } else {
            self.active_tab = self.active_tab.min(self.tabs.len() - 1);
        }
        self.activate_tab(self.active_tab);
        self.flush_backup();
    }

    fn cycle_tab(&mut self, backwards: bool) {
        let count = self.tabs.len();
        self.activate_tab((self.active_tab + if backwards { count - 1 } else { 1 }) % count);
    }

    fn open_path(&mut self, path: &Path) {
        let path = paths::normal(path);
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.document.path().is_some_and(|p| paths::same(p, &path)))
        {
            self.activate_tab(index);
            return;
        }
        match Document::load_with(&path, Encoding::fallback(self.lang())) {
            Ok(document) => self.add_document(document),
            Err(err) => self.show_error("dialog.open_error", &err),
        }
    }

    fn open_with_dialog(&mut self) {
        if let Some(path) = self.markdown_dialog().pick_file() {
            self.open_path(&path);
        }
    }

    fn reopen(&mut self, encoding: Encoding) {
        let Some(path) = self.tabs[self.active_tab].document.path() else {
            return;
        };
        match Document::load_as(path, encoding) {
            Ok(document) => {
                self.tabs[self.active_tab] = Tab::new(document);
                self.flush_backup();
            }
            Err(err) => self.show_error("dialog.open_error", &err),
        }
    }

    fn save(&mut self) -> bool {
        match self.tabs[self.active_tab]
            .document
            .path()
            .map(Path::to_path_buf)
        {
            Some(path) => self.save_to(&path),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) -> bool {
        let Some(path) = self
            .markdown_dialog()
            .set_file_name("untitled.md")
            .save_file()
        else {
            return false;
        };
        self.save_to(&path)
    }

    fn save_to(&mut self, path: &Path) -> bool {
        if self.is_open_elsewhere(path, Some(self.active_tab)) {
            self.show_already_open(path);
            return false;
        }
        match self.tabs[self.active_tab].document.save_to(path) {
            Ok(()) => {
                self.persist_session();
                self.flush_backup()
            }
            Err(err) => {
                self.show_error("dialog.save_error", &err);
                false
            }
        }
    }

    fn is_open_elsewhere(&self, path: &Path, except: Option<usize>) -> bool {
        self.tabs.iter().enumerate().any(|(index, tab)| {
            Some(index) != except && tab.document.path().is_some_and(|p| paths::same(p, path))
        })
    }

    fn export(&mut self, format: ExportFormat) {
        let document = &self.tabs[self.active_tab].document;
        let stem = document.path().and_then(Path::file_stem).map_or_else(
            || "untitled".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
        let source = document.path().map(Path::to_path_buf);
        let Some(path) = self
            .file_dialog(format.label(), &[format.extension()])
            .set_file_name(format!("{stem}.{}", format.extension()))
            .save_file()
        else {
            return;
        };
        if self.is_open_elsewhere(&path, None) {
            self.show_already_open(&path);
            return;
        }
        let text = self.tabs[self.active_tab].document.text();
        let bytes = match format {
            ExportFormat::Html => Ok(export::to_html(text, &stem).into_bytes()),
            ExportFormat::Pdf => export::to_pdf(text, source.as_deref()),
        };
        let written = bytes
            .and_then(|bytes| document::write_atomic(&path, &bytes).map_err(|err| err.to_string()));
        if let Err(err) = written {
            self.show_error("dialog.export_error", &std::io::Error::other(err));
        }
    }

    fn markdown_dialog(&self) -> rfd::FileDialog {
        self.file_dialog("Markdown", &["md", "markdown", "txt"])
    }

    fn file_dialog(&self, name: &str, extensions: &[&str]) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new().add_filter(name, extensions);
        if let Some(dir) = self.tabs[self.active_tab]
            .document
            .path()
            .and_then(Path::parent)
        {
            dialog = dialog.set_directory(dir);
        }
        dialog
    }

    fn show_already_open(&mut self, path: &Path) {
        self.show_error(
            "dialog.file_already_open",
            &std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                path.display().to_string(),
            ),
        );
    }

    fn show_error(&mut self, key: &str, err: &std::io::Error) {
        self.modal = Modal::Error(format!("{}: {err}", self.t(key)));
        self.pending = None;
    }

    fn session(&self) -> Session {
        Session::capture(self.tabs.iter().map(|tab| &tab.document), self.active_tab)
    }

    fn restore_session(&mut self) -> bool {
        match self.backups.load() {
            Ok(Some(session)) => {
                let (documents, active) = session.restore();
                self.tabs = documents.into_iter().map(Tab::new).collect();
                self.active_tab = active;
                if self.tabs.is_empty() {
                    self.new_document();
                }
                true
            }
            Ok(None) => false,
            Err(err) => {
                self.show_error("dialog.recovery_error", &err);
                false
            }
        }
    }

    fn flush_backup(&mut self) -> bool {
        let session = self.session();
        match self.backups.flush(session) {
            Ok(()) => true,
            Err(err) => {
                self.show_error("dialog.backup_error", &err);
                false
            }
        }
    }

    fn backup_tick(&mut self, ctx: &egui::Context) {
        if let Some(delay) = self
            .backups
            .observe(self.session(), std::time::Instant::now())
        {
            if delay.is_zero() {
                if !self.flush_backup() {
                    ctx.request_repaint();
                    ctx.request_repaint_after(backup::DEBOUNCE);
                }
            } else {
                ctx.request_repaint_after(delay);
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use shortcuts as sc;
        let pressed = |shortcut| ctx.input_mut(|i| i.consume_shortcut(&shortcut));

        let redo = pressed(sc::REDO) || pressed(sc::REDO_ALT);
        if (redo || pressed(sc::UNDO)) && self.settings.mode != ViewMode::Preview {
            editing::undo(ctx, &mut self.tabs[self.active_tab], redo);
        }

        if pressed(sc::PREVIOUS_TAB) {
            self.cycle_tab(true);
        } else if pressed(sc::NEXT_TAB) {
            self.cycle_tab(false);
        }
        if pressed(sc::CLOSE_TAB) {
            self.request(ctx, PendingAction::CloseTab(self.active_tab));
        }
        if pressed(sc::NEW) {
            self.request(ctx, PendingAction::New);
        }
        if pressed(sc::OPEN) {
            self.request(ctx, PendingAction::Open);
        }

        if pressed(sc::SAVE_AS) {
            self.save_as();
        } else if pressed(sc::SAVE) {
            self.save();
        }

        if pressed(sc::MODE_EDIT) {
            self.settings.mode = ViewMode::Edit;
        }
        if pressed(sc::MODE_PREVIEW) {
            self.settings.mode = ViewMode::Preview;
        }
        if pressed(sc::MODE_SPLIT) {
            self.settings.mode = ViewMode::Split;
        }
        if pressed(sc::MODE_HYBRID) {
            self.settings.mode = ViewMode::Hybrid;
        }
        if pressed(sc::MODE_TOGGLE) {
            self.settings.mode = self.settings.mode.next();
        }
        if pressed(sc::SYNC_SCROLL) {
            self.settings.sync_scroll = !self.settings.sync_scroll;
        }

        for (shortcut, action) in [
            (sc::BOLD, TextAction::Bold),
            (sc::ITALIC, TextAction::Italic),
            (sc::CODE, TextAction::Code),
            (sc::LINK, TextAction::Link),
            (sc::HEADING, TextAction::Heading),
        ] {
            if pressed(shortcut) && self.settings.mode != ViewMode::Preview {
                self.queued_text_action = Some(action);
            }
        }

        if pressed(sc::ZOOM_IN) || pressed(sc::ZOOM_IN_PLUS) {
            self.settings.zoom_by(settings::ZOOM_STEP);
        }
        if pressed(sc::ZOOM_OUT) {
            self.settings.zoom_by(-settings::ZOOM_STEP);
        }
        if pressed(sc::ZOOM_RESET) {
            self.settings.zoom = 1.0;
        }
    }

    fn sync_visuals(&mut self, ctx: &egui::Context) {
        crate::fonts::editor_font(ctx, self.settings.font.as_deref(), self.settings.font_size);
        if self.applied_theme != Some(self.settings.theme) {
            ctx.options_mut(|options| options.zoom_with_keyboard = false);
            self.settings.theme.apply(ctx);
            self.applied_theme = Some(self.settings.theme);
        }
        if (self.applied_zoom - self.settings.zoom).abs() > f32::EPSILON {
            ctx.set_zoom_factor(self.settings.zoom);
            self.applied_zoom = self.settings.zoom;
        }
    }

    fn handle_frame_events(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.flush_backup() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        if self.modal.is_none() {
            let dropped: Vec<_> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|file| file.path().to_path_buf())
                    .collect()
            });
            for path in dropped {
                self.open_path(&path);
            }
        }

        let composing = ctx.input(|i| {
            i.events.iter().rev().find_map(|event| match event {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    Some(!matches!(text.as_str(), "" | "\n" | "\r"))
                }
                egui::Event::Ime(egui::ImeEvent::Commit(_)) => Some(false),
                _ => None,
            })
        });
        if let Some(composing) = composing {
            self.tabs[self.active_tab].ime_composing = composing;
        }

        if let Some(action) = self
            .queued_text_action
            .take()
            .filter(|_| self.settings.mode != ViewMode::Preview)
        {
            let tab = &mut self.tabs[self.active_tab];
            editing::apply(ctx, tab.editor_id, tab.document.text_mut(), action);
        }
    }

    fn central_area(&mut self, ui: &mut egui::Ui) {
        let tab = &mut self.tabs[self.active_tab];
        let previous = tab.last_mode.replace(self.settings.mode);
        let changed = previous != Some(self.settings.mode);
        if changed {
            tab.focus_editor = true;
            match previous {
                Some(ViewMode::Preview) => tab.sync.claim(ScrollOwner::Preview),
                Some(ViewMode::Edit | ViewMode::Hybrid) => tab.sync.claim(ScrollOwner::Editor),
                _ => {}
            }
        }
        let resume = (changed && previous.is_some()).then(|| tab.sync.position());
        let (editor_target, preview_target) = self.tabs[self.active_tab]
            .sync
            .targets(self.settings.sync_scroll && self.settings.mode == ViewMode::Split);

        match self.settings.mode {
            ViewMode::Edit | ViewMode::Hybrid => self.editor_pane(ui, None),
            ViewMode::Preview => self.preview_pane(ui, None),
            ViewMode::Split => self.split_panes(ui, editor_target, preview_target),
        }
        self.tabs[self.active_tab].sync.resume = resume;
        if resume.is_some() {
            ui.ctx()
                .request_discard("restore scroll after measuring the new mode");
        }
    }

    fn split_panes(
        &mut self,
        ui: &mut egui::Ui,
        editor_target: Option<f32>,
        preview_target: Option<f32>,
    ) {
        let separator = self.settings.theme.palette().separator;
        let height = ui.available_height();
        let half = ((ui.available_width() - SPLIT_SEPARATOR_WIDTH) / 2.0).max(0.0);
        let pane_size = egui::vec2(half, height);
        let layout = egui::Layout::top_down(egui::Align::Min);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            let (rect, _) = ui.allocate_exact_size(pane_size, egui::Sense::hover());
            let mut editor = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
            editor.set_clip_rect(ui.clip_rect().intersect(rect));
            self.editor_pane(&mut editor, editor_target);

            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(SPLIT_SEPARATOR_WIDTH, height),
                egui::Sense::hover(),
            );
            ui.painter().rect_filled(rect, 0.0, separator);

            let (rect, _) = ui.allocate_exact_size(pane_size, egui::Sense::hover());
            let mut preview = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
            preview.set_clip_rect(ui.clip_rect().intersect(rect));
            self.preview_pane(&mut preview, preview_target);
        });
    }
}

impl eframe::App for MdWeave {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();

        let time = ctx.input(|i| i.time);
        for tab in &mut self.tabs {
            tab.undo.feed_state(time, tab.document.buffer());
        }

        self.sync_visuals(&ctx);
        self.handle_frame_events(&ctx);
        if self.modal.is_none() {
            self.handle_shortcuts(&ctx);
        }
        if !self.modal.is_none() {
            root.disable();
        }
        let title = self.window_title();
        if title != self.applied_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.applied_title = title;
        }

        let palette = self.settings.theme.palette();
        let bar_frame = |horizontal: i8| {
            egui::Frame::new()
                .fill(palette.status_bg)
                .inner_margin(egui::Margin::symmetric(horizontal, 3))
        };

        egui::Panel::top("menu_bar")
            .frame(bar_frame(6))
            .show(root, |ui| self.menu_bar(ui));
        egui::Panel::top("tab_bar")
            .frame(bar_frame(6))
            .show(root, |ui| self.tab_bar(ui));
        egui::Panel::bottom("status_bar")
            .frame(bar_frame(8))
            .show(root, |ui| self.status_bar(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.preview_bg))
            .show(root, |ui| self.central_area(ui));

        self.show_modal(&ctx);
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            tab.undo.feed_state(time, tab.document.buffer());
            tab.ime_composing &= index == self.active_tab;
            if !tab.ime_composing {
                tab.stats = tab.document.stats();
            }
        }
        self.backup_tick(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.flush_backup();
        self.persist_session();
        self.settings.save(storage);
    }

    fn on_exit(&mut self) {
        self.flush_backup();
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;

    fn frame(
        app: &mut MdWeave,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> (egui::Rect, Vec<egui::epaint::ClippedShape>) {
        let mut bounds = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                app.sync_visuals(ctx);
                bounds = ui.available_rect_before_wrap();
                app.split_panes(ui, None, None);
            },
        );
        let shapes = std::mem::take(&mut output.shapes);
        output.drop_without_applying_deltas();
        (bounds, shapes)
    }

    #[test]
    fn split_widths_stay_equal_with_wrapping_scrolling_and_zoom() {
        for zoom in [0.5, 1.0, 2.5] {
            for screen_width in [180.0, 600.0, 1400.0] {
                for (word_wrap, wrap_column) in [(true, None), (true, Some(120)), (false, None)] {
                    let mut app = tests::editor();
                    app.settings.zoom = zoom;
                    app.settings.word_wrap = word_wrap;
                    app.settings.wrap_column = wrap_column;
                    let source = "long words ".repeat(100);
                    app.tabs[0].document = Document::from_text(&source);
                    let ctx = egui::Context::default();
                    let mut bounds = egui::Rect::NOTHING;
                    let mut shapes = Vec::new();
                    for _ in 0..3 {
                        (bounds, shapes) = frame(&mut app, &ctx, screen_width, vec![]);
                    }
                    let separator = shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Rect(rect)
                                if rect.fill == app.settings.theme.palette().separator
                                    && (rect.rect.width() - SPLIT_SEPARATOR_WIDTH).abs() < 0.1 =>
                            {
                                Some(rect.rect)
                            }
                            _ => None,
                        })
                        .expect("split separator");
                    assert!(
                    (separator.center().x - bounds.center().x).abs() < 1.0,
                    "zoom={zoom}, wrap={word_wrap}/{wrap_column:?}: {separator:?} in {bounds:?}"
                );
                    let editor_id = app.tabs[0].editor_id;
                    let editor = ctx
                        .memory(|m| {
                            m.data
                                .get_temp::<sync_scroll::PaneGeom>(editor_id.with("editor_geom"))
                        })
                        .expect("editor geometry");
                    let preview = ctx
                        .memory(|m| {
                            m.data
                                .get_temp::<sync_scroll::PaneGeom>(editor_id.with("preview_geom"))
                        })
                        .expect("preview geometry");
                    assert!(editor.rect.right() <= separator.left() + 1.0);
                    assert!(preview.rect.left() >= separator.right() - 1.0);
                    assert!(preview.rect.right() <= bounds.right() + 1.0);
                    let galley = shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) if text.galley.job.text == source => {
                                Some(&text.galley)
                            }
                            _ => None,
                        })
                        .expect("editor text");
                    if word_wrap {
                        assert!(galley.rows.len() > 1);
                        if wrap_column.is_none() {
                            assert!(galley.size().x <= editor.rect.width() + 1.0);
                        }
                    } else {
                        assert_eq!(galley.rows.len(), 1);
                        assert!(galley.size().x > editor.rect.width());
                    }
                }
            }
        }
    }

    #[test]
    fn split_keeps_unwrapped_text_horizontally_scrollable() {
        let mut app = tests::editor();
        app.settings.word_wrap = false;
        app.settings.ruler = false;
        let source = "word ".repeat(100);
        app.tabs[0].document = Document::from_text(&source);
        let ctx = egui::Context::default();
        let origin = |shapes: &[egui::epaint::ClippedShape]| {
            shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == source => Some(text.pos.x),
                    _ => None,
                })
                .expect("editor text")
        };
        for _ in 0..3 {
            frame(&mut app, &ctx, 600.0, vec![]);
        }
        let before = origin(&frame(&mut app, &ctx, 600.0, vec![]).1);
        let geom = ctx
            .memory(|m| {
                m.data
                    .get_temp::<sync_scroll::PaneGeom>(app.tabs[0].editor_id.with("editor_geom"))
            })
            .expect("editor geometry");
        frame(
            &mut app,
            &ctx,
            600.0,
            vec![egui::Event::PointerMoved(geom.rect.center())],
        );
        frame(
            &mut app,
            &ctx,
            600.0,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(-120.0, 0.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        for _ in 0..6 {
            frame(&mut app, &ctx, 600.0, vec![]);
        }
        let after = origin(&frame(&mut app, &ctx, 600.0, vec![]).1);
        assert!(
            after < before - 10.0,
            "text must scroll horizontally: {before} -> {after}"
        );
        assert_eq!(app.tabs[0].document.text(), source);
    }
}
