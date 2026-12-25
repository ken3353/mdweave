use egui::RichText;

use super::dialogs::{Modal, PendingAction};
use super::settings::{ViewMode, ZOOM_STEP};
use super::{shortcuts, Encoding, ExportFormat, MdWeave, TextAction};
use crate::i18n::Lang;
use crate::theme::Theme;

const THEME_SWATCH_SIZE: f32 = 12.0;
const FONT_SIZES: [f32; 8] = [10.0, 12.0, 13.0, 14.0, 16.0, 18.0, 20.0, 24.0];
const FONT_LIST_HEIGHT: f32 = 320.0;

impl MdWeave {
    pub(super) fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let mut close = None;
        let mut selected = None;
        let count = self.tabs.len();
        let shown = ui.scope_id().with("shown");
        let active = (self.tabs[self.active_tab].editor_id, ui.available_width());
        let moved = ui.data(|data| data.get_temp(shown)) != Some(active);
        ui.data_mut(|data| data.insert_temp(shown, active));
        ui.style_mut().always_scroll_the_only_direction = true;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 32.0).max(0.0);
            let label_width = (width - 48.0).clamp(32.0, 220.0);
            egui::ScrollArea::horizontal()
                .max_width(width)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (index, tab) in self.tabs.iter().enumerate() {
                            let name = tab.document.display_name(self.t("status.untitled"));
                            let label = if tab.document.is_modified() {
                                format!("*{name}")
                            } else {
                                name
                            };
                            let label = ui
                                .allocate_ui(
                                    egui::vec2(label_width, ui.spacing().interact_size.y),
                                    |ui| {
                                        ui.add(
                                            egui::Button::selectable(
                                                index == self.active_tab,
                                                label,
                                            )
                                            .truncate(),
                                        )
                                    },
                                )
                                .inner
                                .on_hover_text(
                                    tab.document
                                        .path()
                                        .map_or_else(String::new, |p| p.display().to_string()),
                                );
                            let button =
                                ui.small_button("×").on_hover_text(self.t("file.close_tab"));
                            if moved && index == self.active_tab {
                                ui.scroll_to_rect(label.rect.union(button.rect), None);
                            }
                            if label.clicked() {
                                selected = Some(index);
                            }
                            if button.clicked() {
                                close = Some(PendingAction::CloseTab(index));
                            }
                            let after = count - 1 - index;
                            (label | button).context_menu(|ui| {
                                for (key, action) in [
                                    ("file.close_tab", PendingAction::CloseTab(index)),
                                    ("tab.close_others", PendingAction::CloseTabs(index, after)),
                                    ("tab.close_right", PendingAction::CloseTabs(0, after)),
                                    ("tab.close_all", PendingAction::CloseTabs(count, 0)),
                                ] {
                                    let enabled = action != PendingAction::CloseTabs(0, 0);
                                    if ui
                                        .add_enabled(enabled, egui::Button::new(self.t(key)))
                                        .clicked()
                                    {
                                        ui.close();
                                        close = Some(action);
                                    }
                                }
                            });
                            ui.separator();
                        }
                    });
                });
            if ui
                .small_button("+")
                .on_hover_text(self.t("file.new"))
                .clicked()
            {
                self.new_document();
            }
        });
        if let Some(index) = selected {
            self.activate_tab(index);
        }
        if let Some(action) = close {
            self.request(ui.ctx(), action);
        }
    }

    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            if ui.ctx().content_rect().height() < 200.0 && ui.available_width() < 800.0 {
                ui.menu_button(self.t("menu.main"), |ui| self.menus(ui, &ctx));
                let mode = match self.settings.mode {
                    ViewMode::Edit => "mode.edit",
                    ViewMode::Preview => "mode.preview",
                    ViewMode::Split => "mode.split",
                    ViewMode::Hybrid => "mode.hybrid",
                };
                ui.menu_button(self.t(mode), |ui| self.mode_menu(ui));
                return;
            }
            ui.horizontal_wrapped(|ui| {
                self.menus(ui, &ctx);
                self.mode_buttons(ui);
            });
        });
    }

    fn menus(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.menu_button(self.t("menu.file"), |ui| self.file_menu(ui, ctx));
        ui.menu_button(self.t("menu.edit"), |ui| self.edit_menu(ui));
        ui.menu_button(self.t("menu.view"), |ui| self.view_menu(ui));
        ui.menu_button(self.t("menu.language"), |ui| self.language_menu(ui));
        ui.menu_button(self.t("menu.theme"), |ui| self.theme_menu(ui));
        ui.menu_button(self.t("menu.font"), |ui| self.font_menu(ui));
        ui.menu_button(self.t("menu.help"), |ui| self.help_menu(ui));
    }

    fn file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if menu_item(ui, self.t("file.new"), shortcuts::NEW, false) {
            self.request(ctx, PendingAction::New);
        }
        if menu_item(ui, self.t("file.open"), shortcuts::OPEN, false) {
            self.request(ctx, PendingAction::Open);
        }
        if menu_item(ui, self.t("file.close_tab"), shortcuts::CLOSE_TAB, false) {
            self.request(ctx, PendingAction::CloseTab(self.active_tab));
        }
        ui.separator();
        if menu_item(ui, self.t("file.save"), shortcuts::SAVE, false) {
            self.save();
        }
        if menu_item(ui, self.t("file.save_as"), shortcuts::SAVE_AS, false) {
            self.save_as();
        }
        ui.menu_button(self.t("file.export"), |ui| {
            for &format in ExportFormat::ALL {
                if ui.button(format!("{}…", format.label())).clicked() {
                    ui.close();
                    self.export(format);
                }
            }
        });
        ui.separator();
        if ui.button(self.t("file.quit")).clicked() {
            ui.close();
            self.request(ctx, PendingAction::Quit);
        }
    }

    fn edit_menu(&mut self, ui: &mut egui::Ui) {
        if self.settings.mode == ViewMode::Preview {
            ui.disable();
        }
        let items = [
            ("edit.bold", shortcuts::BOLD, TextAction::Bold),
            ("edit.italic", shortcuts::ITALIC, TextAction::Italic),
            ("edit.heading", shortcuts::HEADING, TextAction::Heading),
            ("edit.code", shortcuts::CODE, TextAction::Code),
            ("edit.link", shortcuts::LINK, TextAction::Link),
        ];
        for (key, shortcut, action) in items {
            if menu_item(ui, self.t(key), shortcut, false) {
                self.queued_text_action = Some(action);
            }
        }
    }

    fn mode_menu(&mut self, ui: &mut egui::Ui) {
        let modes = [
            ("view.mode_edit", shortcuts::MODE_EDIT, ViewMode::Edit),
            (
                "view.mode_preview",
                shortcuts::MODE_PREVIEW,
                ViewMode::Preview,
            ),
            ("view.mode_split", shortcuts::MODE_SPLIT, ViewMode::Split),
            ("view.mode_hybrid", shortcuts::MODE_HYBRID, ViewMode::Hybrid),
        ];
        for (key, shortcut, mode) in modes {
            if menu_item(ui, self.t(key), shortcut, self.settings.mode == mode) {
                self.settings.mode = mode;
            }
        }
    }

    fn view_menu(&mut self, ui: &mut egui::Ui) {
        self.mode_menu(ui);
        ui.separator();

        let sync = self.settings.sync_scroll;
        if menu_item(ui, self.t("view.sync_scroll"), shortcuts::SYNC_SCROLL, sync) {
            self.settings.sync_scroll = !sync;
        }
        let wrap = self.settings.word_wrap;
        if ui
            .add(egui::Button::new(self.t("view.word_wrap")).selected(wrap))
            .clicked()
        {
            self.settings.word_wrap = !wrap;
            ui.close();
        }
        let label = self.t("view.line_numbers");
        if ui
            .checkbox(&mut self.settings.line_numbers, label)
            .changed()
        {
            ui.close();
        }
        let label = self.t("view.ruler");
        if ui.checkbox(&mut self.settings.ruler, label).changed() {
            ui.close();
        }
        if ui
            .add(
                egui::Button::new(self.t("view.wrap_auto"))
                    .selected(self.settings.wrap_column.is_none()),
            )
            .clicked()
        {
            self.settings.wrap_column = None;
            ui.close();
        }
        ui.separator();

        if menu_item(ui, self.t("view.zoom_in"), shortcuts::ZOOM_IN, false) {
            self.settings.zoom_by(ZOOM_STEP);
        }
        if menu_item(ui, self.t("view.zoom_out"), shortcuts::ZOOM_OUT, false) {
            self.settings.zoom_by(-ZOOM_STEP);
        }
        if menu_item(ui, self.t("view.zoom_reset"), shortcuts::ZOOM_RESET, false) {
            self.settings.zoom = 1.0;
        }
        ui.separator();
        ui.menu_button(self.t("view.encoding"), |ui| self.encoding_menu(ui));
    }

    fn encoding_menu(&mut self, ui: &mut egui::Ui) {
        let document = &self.tabs[self.active_tab].document;
        let current = document.encoding();
        let has_path = document.path().is_some();
        ui.menu_button(self.t("encoding.reopen"), |ui| {
            ui.add_enabled_ui(has_path, |ui| {
                for &encoding in Encoding::ALL {
                    if ui
                        .selectable_label(current == encoding, encoding.label())
                        .clicked()
                    {
                        self.request(ui.ctx(), PendingAction::Reopen(encoding));
                        ui.close();
                    }
                }
            });
        });
        ui.menu_button(self.t("encoding.save"), |ui| {
            for &encoding in Encoding::ALL {
                if ui
                    .selectable_label(current == encoding, encoding.label())
                    .clicked()
                {
                    self.tabs[self.active_tab].document.set_encoding(encoding);
                    self.save();
                    ui.close();
                }
            }
        });
    }

    fn language_menu(&mut self, ui: &mut egui::Ui) {
        let system_label = format!(
            "{} ({})",
            self.t("lang.system"),
            self.settings.system_lang.native_name()
        );
        if ui
            .radio(self.settings.lang.is_none(), system_label)
            .clicked()
        {
            self.settings.lang = None;
            ui.close();
        }
        ui.separator();
        for &lang in Lang::ALL {
            if ui
                .radio(self.settings.lang == Some(lang), lang.native_name())
                .clicked()
            {
                self.settings.lang = Some(lang);
                ui.close();
            }
        }
    }

    fn theme_menu(&mut self, ui: &mut egui::Ui) {
        for &theme in Theme::ALL {
            ui.horizontal(|ui| {
                theme_swatch(ui, theme);
                if ui
                    .radio(self.settings.theme == theme, theme.name())
                    .clicked()
                {
                    self.settings.theme = theme;
                    ui.close();
                }
            });
        }
    }

    fn font_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(self.t("font.size"), |ui| {
            let mut sizes = FONT_SIZES.to_vec();
            if !sizes.contains(&self.settings.font_size) {
                sizes.push(self.settings.font_size);
                sizes.sort_by(f32::total_cmp);
            }
            for size in sizes {
                if ui
                    .radio_value(&mut self.settings.font_size, size, size.to_string())
                    .clicked()
                {
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui
            .radio(self.settings.font.is_none(), self.t("font.default"))
            .clicked()
        {
            self.settings.font = None;
            ui.close();
        }
        egui::ScrollArea::vertical()
            .max_height(FONT_LIST_HEIGHT)
            .show(ui, |ui| {
                for name in crate::fonts::families() {
                    if ui
                        .radio(self.settings.font.as_deref() == Some(name), name)
                        .clicked()
                    {
                        self.settings.font = Some(name.clone());
                        ui.close();
                    }
                }
            });
    }

    fn help_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button(self.t("help.shortcuts")).clicked() {
            self.modal = Modal::Shortcuts;
            ui.close();
        }
        if ui.button(self.t("help.about")).clicked() {
            self.modal = Modal::About;
            ui.close();
        }
    }

    fn mode_buttons(&mut self, ui: &mut egui::Ui) {
        let buttons = [
            ("mode.hybrid", "view.mode_hybrid", ViewMode::Hybrid),
            ("mode.split", "view.mode_split", ViewMode::Split),
            ("mode.preview", "view.mode_preview", ViewMode::Preview),
            ("mode.edit", "view.mode_edit", ViewMode::Edit),
        ];
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width: f32 = buttons
            .iter()
            .map(|(label, _, _)| {
                ui.painter()
                    .layout_no_wrap(self.t(label).to_owned(), font.clone(), egui::Color32::WHITE)
                    .size()
                    .x
                    + 2.0 * ui.spacing().button_padding.x
                    + ui.spacing().item_spacing.x
            })
            .sum();
        if ui.available_size_before_wrap().x < width {
            ui.end_row();
        }
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
            |ui| {
                for (label, key, mode) in buttons {
                    if ui
                        .selectable_label(self.settings.mode == mode, self.t(label))
                        .on_hover_text(self.t(key))
                        .clicked()
                    {
                        self.settings.mode = mode;
                    }
                }
            },
        );
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let tab = &self.tabs[self.active_tab];
        let stats = tab.stats;
        let selected = egui::text_edit::TextEditState::load(ui.ctx(), tab.editor_id)
            .filter(|_| !tab.ime_composing)
            .and_then(|state| state.cursor.char_range())
            .map_or(0, |range| {
                range.primary.index.0.abs_diff(range.secondary.index.0)
            });

        ui.horizontal(|ui| {
            ui.visuals_mut().override_text_color = Some(palette.status_fg);

            let path = self.tabs[self.active_tab].document.path().map_or_else(
                || self.t("status.untitled").to_owned(),
                |p| p.display().to_string(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let compact = ui.available_width() < 560.0;
                if compact {
                    ui.spacing_mut().item_spacing.x = 3.0;
                }
                let encoding = self.tabs[self.active_tab].document.encoding();
                ui.menu_button(RichText::new(encoding.label()).small(), |ui| {
                    self.encoding_menu(ui);
                });
                let counters = [
                    ("status.lines", stats.lines),
                    ("status.chars", stats.chars),
                    ("status.selected", selected),
                ];
                let counts = |ui: &mut egui::Ui| {
                    for (key, value) in counters {
                        if key == "status.selected" && value == 0 {
                            continue;
                        }
                        ui.separator();
                        ui.label(RichText::new(format!("{}: {value}", self.t(key))).small());
                    }
                };
                if compact {
                    ui.menu_button("…", |ui| {
                        ui.label(&path);
                        counts(ui);
                    });
                } else {
                    counts(ui);
                    ui.separator();
                }

                let sync = self.settings.sync_scroll;
                let icon = if sync { "🔗" } else { "⛓" };
                if ui
                    .selectable_label(sync, icon)
                    .on_hover_text(self.t("view.sync_scroll"))
                    .clicked()
                {
                    self.settings.sync_scroll = !sync;
                }
                if !compact {
                    ui.separator();
                }

                let zoom = format!("{:.0}%", self.settings.zoom * 100.0);
                ui.label(RichText::new(zoom).small());
                if self.tabs[self.active_tab].document.is_modified() {
                    let modified = self.t("status.modified");
                    let text = if compact {
                        "●".to_owned()
                    } else {
                        format!("● {modified}")
                    };
                    ui.label(RichText::new(text).small().color(palette.accent))
                        .on_hover_text(modified);
                }
                if ui.available_width() > 16.0 {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(path).small()).truncate());
                    });
                }
            });
        });
    }
}

fn menu_item(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: egui::KeyboardShortcut,
    selected: bool,
) -> bool {
    let button = egui::Button::new(label)
        .selected(selected)
        .shortcut_text(shortcuts::label(shortcut));
    let clicked = ui.add(button).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn theme_swatch(ui: &mut egui::Ui, theme: Theme) {
    let palette = theme.palette();
    let (rect, _) =
        ui.allocate_exact_size(egui::Vec2::splat(THEME_SWATCH_SIZE), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2.0, palette.editor_bg);
    ui.painter().rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, palette.accent),
        egui::StrokeKind::Inside,
    );
}
