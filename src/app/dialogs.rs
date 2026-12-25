use super::{shortcuts, Encoding, MdWeave};
use crate::i18n::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingAction {
    New,
    Open,
    CloseTab(usize),
    CloseTabs(usize, usize),
    Reopen(Encoding),
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Modal {
    #[default]
    None,
    UnsavedChanges,
    Error(String),
    About,
    Shortcuts,
}

impl Modal {
    pub(super) fn is_none(&self) -> bool {
        *self == Self::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

impl MdWeave {
    pub(super) fn request(&mut self, ctx: &egui::Context, action: PendingAction) {
        if !self.modal.is_none() {
            return;
        }
        let dirty = match action {
            PendingAction::CloseTab(index) => {
                self.active_tab = index;
                self.tabs[index].document.is_modified()
            }
            PendingAction::New
            | PendingAction::Open
            | PendingAction::CloseTabs(..)
            | PendingAction::Quit => false,
            PendingAction::Reopen(_) => self.tabs[self.active_tab].document.is_modified(),
        };
        if dirty {
            self.pending = Some(action);
            self.modal = Modal::UnsavedChanges;
        } else {
            self.run(ctx, action);
        }
    }

    fn run(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::New => self.new_document(),
            PendingAction::Open => self.open_with_dialog(),
            PendingAction::CloseTab(index) => self.close_tab(index),
            PendingAction::CloseTabs(before, after) => self.close_tabs(before, after),
            PendingAction::Reopen(encoding) => self.reopen(encoding),
            PendingAction::Quit => {
                if self.flush_backup() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn close_tabs(&mut self, mut before: usize, mut after: usize) {
        while before + after > 0 {
            let index = if before > 0 {
                0
            } else {
                self.tabs.len() - after
            };
            if self.tabs[index].document.is_modified() {
                self.active_tab = index;
                self.pending = Some(PendingAction::CloseTabs(before, after));
                self.modal = Modal::UnsavedChanges;
                return;
            }
            self.close_tab(index);
            if before > 0 {
                before -= 1;
            } else {
                after -= 1;
            }
        }
    }

    pub(super) fn show_modal(&mut self, ctx: &egui::Context) {
        match self.modal.clone() {
            Modal::None => {}
            Modal::UnsavedChanges => self.unsaved_changes_dialog(ctx),
            Modal::Error(message) => self.error_dialog(ctx, &message),
            Modal::About => self.about_dialog(ctx),
            Modal::Shortcuts => self.shortcuts_dialog(ctx),
        }
    }

    fn unsaved_changes_dialog(&mut self, ctx: &egui::Context) {
        let mut choice = None;
        let mut open = true;
        centered_window(self.t("dialog.unsaved_title"))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.add(
                    egui::Label::new(
                        self.tabs[self.active_tab]
                            .document
                            .display_name(self.t("status.untitled")),
                    )
                    .truncate(),
                );
                ui.label(self.t("dialog.unsaved_body"));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(self.t("dialog.save")).clicked() {
                        choice = Some(UnsavedChoice::Save);
                    }
                    if ui.button(self.t("dialog.discard")).clicked() {
                        choice = Some(UnsavedChoice::Discard);
                    }
                    if ui.button(self.t("dialog.cancel")).clicked() {
                        choice = Some(UnsavedChoice::Cancel);
                    }
                });
            });
        if !open {
            choice = Some(UnsavedChoice::Cancel);
        }

        match choice {
            None => {}
            Some(UnsavedChoice::Cancel) => {
                self.pending = None;
                self.modal = Modal::None;
                self.activate_tab(self.active_tab);
            }
            Some(UnsavedChoice::Save) => {
                if self.save() {
                    self.modal = Modal::None;
                    self.run_pending(ctx);
                }
            }
            Some(UnsavedChoice::Discard) => {
                if !matches!(self.pending, Some(PendingAction::Reopen(_))) {
                    self.tabs[self.active_tab].document.mark_saved();
                }
                self.modal = Modal::None;
                self.run_pending(ctx);
            }
        }
    }

    pub(super) fn run_pending(&mut self, ctx: &egui::Context) {
        if let Some(action) = self.pending.take() {
            self.run(ctx, action);
        }
    }

    fn error_dialog(&mut self, ctx: &egui::Context, message: &str) {
        let mut open = true;
        let mut dismissed = false;
        centered_window("⚠").open(&mut open).show(ctx, |ui| {
            ui.label(message);
            ui.add_space(8.0);
            dismissed = ui.button("OK").clicked();
        });
        if dismissed || !open {
            self.modal = Modal::None;
        }
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        let mut open = true;
        centered_window(tr(lang, "help.about"))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.heading("mdweave");
                ui.label(concat!("v", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label(tr(lang, "help.about_body"));
                ui.add_space(6.0);
                ui.hyperlink("https://github.com/emilk/egui");
            });
        if !open {
            self.modal = Modal::None;
        }
    }

    fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        let mut open = true;
        let mut dismissed =
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        centered_window(tr(lang, "help.shortcuts"))
            .default_width(680.0)
            .open(&mut open)
            .show(ctx, |ui| {
                egui::ScrollArea::both()
                    .min_scrolled_height(0.0)
                    .max_height((ctx.content_rect().height() - 100.0).max(0.0))
                    .show(ui, |ui| {
                        egui::Grid::new("shortcuts_grid")
                            .striped(true)
                            .num_columns(2)
                            .show(ui, |ui| {
                                for &(key, shortcut) in shortcuts::HELP_ROWS {
                                    ui.label(tr(lang, key));
                                    ui.monospace(shortcuts::label(shortcut));
                                    ui.end_row();
                                }
                                let cycle = format!(
                                    "{} → {} → {} → {}",
                                    tr(lang, "view.mode_edit"),
                                    tr(lang, "view.mode_preview"),
                                    tr(lang, "view.mode_split"),
                                    tr(lang, "view.mode_hybrid")
                                );
                                ui.label(cycle);
                                ui.monospace(shortcuts::label(shortcuts::MODE_TOGGLE));
                                ui.end_row();
                            });
                    });
                ui.add_space(8.0);
                dismissed |= ui.button(tr(lang, "dialog.close")).clicked();
            });
        if dismissed || !open {
            self.modal = Modal::None;
        }
    }
}

fn centered_window(title: &str) -> egui::Window<'_> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
}
