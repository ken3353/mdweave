use std::ops::Range;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::{TextEditOutput, TextEditState};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use super::editing::char_to_byte;
use super::sync_scroll::{user_scrolled, PaneGeom, ScrollOwner};
use super::{editor_chrome, hybrid_blocks, hybrid_lines, hybrid_media, MdWeave, ViewMode};

const PREVIEW_BOTTOM_PADDING: f32 = 24.0;

const PREVIEW_FONT_SCALE: f32 = 8.0 / 7.0;

const PREVIEW_CODE_SCALE: f32 = 0.875;

const PREVIEW_COLUMN_EM: f32 = 45.0;

pub(super) fn preview_font_size(editor_size: f32) -> f32 {
    editor_size * PREVIEW_FONT_SCALE
}

fn reading_column(ui: &egui::Ui, available: f32) -> (f32, f32) {
    let size = ui.style().text_styles[&egui::TextStyle::Body].size;
    let bleed = egui_commonmark::code_inset(ui).x;
    let column = (size * PREVIEW_COLUMN_EM)
        .min(available - bleed * 2.0)
        .max(0.0);
    (column, (available - column) / 2.0)
}

fn preview_viewer(
    ui: &egui::Ui,
    syntax: &str,
    base: &str,
    column: f32,
) -> CommonMarkViewer<'static> {
    CommonMarkViewer::new()
        .bold_family(crate::fonts::bold_family(ui))
        .syntax_theme_light(syntax)
        .syntax_theme_dark(syntax)
        .default_implicit_uri_scheme(format!("{}/", base.trim_end_matches('/')))
        .max_image_width(Some(column as usize))
}

fn column_ui(parent: &mut egui::Ui, margin: f32, width: f32) -> (egui::Rect, egui::Ui) {
    let outer = parent.available_rect_before_wrap();
    let left = outer.left() + margin;
    let rect = egui::Rect::from_min_max(
        egui::pos2(left, outer.top()),
        egui::pos2(left + width, f32::INFINITY),
    );
    let builder = egui::UiBuilder::new()
        .max_rect(rect)
        .layout(egui::Layout::top_down(egui::Align::Min));
    (rect, parent.new_child(builder))
}

fn char_range(range: CCursorRange) -> Range<usize> {
    range.primary.index.0..range.secondary.index.0
}

fn byte_range(text: &str, chars: &Range<usize>) -> Range<usize> {
    char_to_byte(text, chars.start)..char_to_byte(text, chars.end)
}

fn restore_state(
    ctx: &egui::Context,
    id: egui::Id,
    output: &mut TextEditOutput,
    state: TextEditState,
) {
    output.cursor_range = state.cursor.char_range();
    output.state = state;
    output.state.clone().store(ctx, id);
}

fn place_cursor(
    ctx: &egui::Context,
    id: egui::Id,
    output: &mut TextEditOutput,
    cursor: CCursorRange,
) {
    output.state.cursor.set_char_range(Some(cursor));
    output.state.clone().store(ctx, id);
    output.cursor_range = Some(cursor);
}

fn scroll_while_selecting(ui: &egui::Ui) {
    let viewport = ui.clip_rect();
    let delta = ui.input(|input| {
        let pointer = &input.pointer;
        let (origin, pos) = (pointer.press_origin()?, pointer.interact_pos()?);
        if !pointer.primary_down() || !viewport.contains(origin) {
            return None;
        }
        let past = |pos: f32, range: egui::Rangef| {
            ((pos - range.max).max(0.0) - (range.min - pos).max(0.0)).clamp(-80.0, 80.0)
        };
        let past = egui::vec2(
            past(pos.x, viewport.x_range()),
            past(pos.y, viewport.y_range()),
        );
        (past != egui::Vec2::ZERO).then(|| -past * 12.0 * input.stable_dt.min(0.1))
    });
    if let Some(delta) = delta {
        ui.scroll_with_delta_animation(delta, egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
}

fn reading_fonts(
    ctx: &egui::Context,
    editor_font: Option<&str>,
    editor_size: f32,
) -> (egui::FontId, egui::FontId) {
    let size = preview_font_size(editor_size);
    let body = crate::fonts::reading_font(ctx, size);
    let mono = crate::fonts::editor_font(ctx, editor_font, size * PREVIEW_CODE_SCALE);
    (body, mono)
}

impl MdWeave {
    #[expect(clippy::too_many_lines)]
    pub(super) fn editor_pane(&mut self, ui: &mut egui::Ui, target_ratio: Option<f32>) {
        let palette = self.settings.theme.palette();
        let lang = self.lang();
        let hybrid = self.settings.mode == ViewMode::Hybrid;
        let (font, mono) = if hybrid {
            reading_fonts(
                ui.ctx(),
                self.settings.font.as_deref(),
                self.settings.font_size,
            )
        } else {
            let font = crate::fonts::editor_font(
                ui.ctx(),
                self.settings.font.as_deref(),
                self.settings.font_size,
            );
            (font.clone(), font)
        };
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Monospace, mono);
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Body, font.clone());
        let unit = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
        let tab = &mut self.tabs[self.active_tab];
        let base_dir = tab
            .document
            .path()
            .and_then(|path| path.parent())
            .map(std::path::Path::to_path_buf);
        let word_wrap = self.settings.word_wrap;
        let wrap_column = self.settings.wrap_column;
        let line_numbers = self.settings.line_numbers && !hybrid;
        let gutter_width = if line_numbers {
            editor_chrome::gutter_width(ui, tab.document.text(), &font)
        } else {
            0.0
        };
        let state = TextEditState::load(ui.ctx(), tab.editor_id);
        let selection = state
            .as_ref()
            .and_then(|state| state.cursor.char_range())
            .map_or(tab.cursor..tab.cursor, char_range);
        let measure = std::cell::RefCell::new(std::mem::take(&mut tab.hybrid_measure));
        let collapsed = std::cell::RefCell::new(None::<hybrid_blocks::Collapsed>);
        let fills = std::cell::RefCell::new(Vec::new());
        let row_height = ui.text_style_height(&egui::TextStyle::Body);
        let image_base = if hybrid {
            hybrid_media::image_uri(base_dir.as_deref(), "")
        } else {
            String::new()
        };

        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
            let wrap_width = if hybrid {
                wrap_width
            } else {
                editor_chrome::wrap_width(word_wrap, wrap_column, wrap_width, unit)
            };
            let mut outline = hybrid.then(|| hybrid_lines::outline(ui, buf.as_str()));
            let mut job = if let Some(outline) = &outline {
                super::hybrid::layout_lines(
                    ui,
                    buf.as_str(),
                    selection.clone(),
                    palette,
                    wrap_width,
                    outline,
                )
            } else {
                egui::text::LayoutJob::single_section(
                    buf.as_str().to_owned(),
                    egui::TextFormat {
                        font_id: font.clone(),
                        color: palette.editor_fg,
                        line_height: Some(font.size * egui_commonmark::BODY_LINE_SCALE),
                        ..Default::default()
                    },
                )
            };
            job.wrap.max_width = wrap_width;
            if let Some(outline) = &mut outline {
                hybrid_media::layout(
                    ui,
                    &mut job,
                    selection.clone(),
                    base_dir.as_deref(),
                    outline,
                );
                let text = buf.as_str();
                let bytes = byte_range(text, &selection);
                let info = hybrid_blocks::collapse(&mut job, bytes, &measure.borrow(), row_height);
                *fills.borrow_mut() = egui_commonmark::take_fills(&mut job);
                let shown = info.active_bytes();
                if !info.strip {
                    let reveal = super::hybrid::reveal_lines(text, selection.clone());
                    outline.space(ui, &shown, &reveal);
                }
                *collapsed.borrow_mut() = Some(info);
                return outline.galley(ui, job, &shown);
            }
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };

        let geom_id = tab.editor_id.with("editor_geom");
        let editor_id = tab.editor_id;
        if std::mem::take(&mut tab.focus_editor) {
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
        let frame = if hybrid {
            egui::Frame::new()
                .fill(palette.preview_bg)
                .inner_margin(egui::Margin::same(16))
        } else {
            egui::Frame::new()
                .fill(palette.editor_bg)
                .inner_margin(egui::Margin::same(8))
        };

        frame.show(ui, |ui| {
            let pane_width = ui.available_width();
            let ruler =
                (self.settings.ruler && !hybrid && ui.available_height() >= font.size * 2.0 + 67.0)
                    .then(|| {
                        ui.allocate_exact_size(
                            egui::vec2(pane_width, font.size * 2.0),
                            egui::Sense::click_and_drag(),
                        )
                    });
            let inset = if line_numbers { 6.0 } else { 0.0 };
            let mut scroll = egui::ScrollArea::both()
                .id_salt(tab.editor_id.with("editor_scroll"))
                .max_width((pane_width - gutter_width - inset).max(0.0))
                .min_scrolled_width(0.0)
                .auto_shrink([false, false]);

            let previous = ui.memory(|m| m.data.get_temp::<PaneGeom>(geom_id).unwrap_or_default());
            let focused = ui.memory(|m| m.has_focus(editor_id));
            let scrolled = user_scrolled(ui, previous.rect, focused);
            let target_ratio = tab.sync.target(ScrollOwner::Editor, scrolled, target_ratio);
            if let Some(ratio) = target_ratio {
                scroll = scroll.vertical_scroll_offset(previous.offset_for_ratio(ratio));
            }
            if let Some(offset) = tab.hybrid_scroll.take().filter(|_| hybrid) {
                scroll = scroll.vertical_scroll_offset(offset);
            }
            let mut scroll_shift = 0.0_f32;
            let mut shown = 0..usize::MAX;
            let mut below_shift = 0.0;

            let (gutter, out) = ui
                .horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (gutter, _) = ui.allocate_exact_size(
                        egui::vec2(gutter_width, ui.available_height()),
                        egui::Sense::hover(),
                    );
                    if line_numbers {
                        ui.add_space(inset);
                    }
                    let out = scroll.show_viewport(ui, |parent, viewport| {
                        let (width, margin) = if hybrid {
                            reading_column(parent, parent.available_rect_before_wrap().width())
                        } else if word_wrap {
                            (
                                wrap_column
                                    .map_or(viewport.width(), |column| column as f32 * unit)
                                    .max(viewport.width()),
                                0.0,
                            )
                        } else {
                            (viewport.width(), 0.0)
                        };
                        let outer = parent.available_rect_before_wrap();
                        let (rect, mut column_ui) = column_ui(parent, margin, width);
                        let ui = &mut column_ui;
                        let viewer =
                            |ui: &egui::Ui| preview_viewer(ui, palette.syntax, &image_base, width);
                        let settings =
                            hybrid.then(|| hybrid_blocks::settings_key(ui, width, &image_base));
                        let pixels_per_point = ui.pixels_per_point();
                        let refresh = |ui: &mut egui::Ui,
                                       cache: &mut CommonMarkCache,
                                       text: &str,
                                       settings: u64| {
                            let key = hybrid_blocks::Measure::key(text, settings);
                            if !measure.borrow().is_current(key) {
                                let renderer = viewer(ui);
                                let layout =
                                    hybrid_blocks::measure(ui, rect, cache, text, renderer);
                                measure
                                    .borrow_mut()
                                    .store(key, text, layout, pixels_per_point);
                            }
                            key
                        };
                        if let Some(settings) = settings {
                            refresh(ui, &mut tab.preview_cache, tab.document.text(), settings);
                        }
                        let pastes: Vec<(egui::Pos2, String)> = if hybrid {
                            ui.ctx().input_mut(|input| {
                                let mut pastes = Vec::new();
                                input.events.retain_mut(|event| match event {
                                    egui::Event::MiddleClickPaste { pos, text } => {
                                        pastes.push((*pos, std::mem::take(text)));
                                        false
                                    }
                                    _ => true,
                                });
                                pastes
                            })
                        } else {
                            Vec::new()
                        };
                        let edit = egui::TextEdit::multiline(tab.document.text_mut())
                            .id(editor_id)
                            .code_editor()
                            .desired_width(width)
                            .frame(egui::Frame::NONE)
                            .lock_focus(true)
                            .text_color(palette.editor_fg)
                            .layouter(&mut layouter);
                        let edit = edit.min_size(egui::vec2(width, viewport.height()));
                        let mut output = if hybrid {
                            let layer = egui::LayerId::new(
                                ui.layer_id().order,
                                editor_id.with("hybrid_source"),
                            );
                            ui.ctx().set_sublayer(ui.layer_id(), layer);
                            ui.scope_builder(egui::UiBuilder::new().layer_id(layer), |ui| {
                                edit.show(ui)
                            })
                            .inner
                        } else {
                            edit.show(ui)
                        };
                        if !output.response.changed()
                            && (output.response.context_menu_opened()
                                || (output.response.hovered()
                                    && ui.input(|input| {
                                        input.pointer.button_pressed(egui::PointerButton::Secondary)
                                    })))
                        {
                            if let Some(state) = state.clone() {
                                restore_state(ui.ctx(), editor_id, &mut output, state);
                            }
                        }
                        if let Some(settings) = settings {
                            if let Some((origin, cursor)) = tab.hybrid_press {
                                let held = ui.input(|input| {
                                    input.pointer.primary_down()
                                        && input
                                            .pointer
                                            .interact_pos()
                                            .is_some_and(|pos| pos.distance(origin) < 6.0)
                                });
                                if held {
                                    place_cursor(ui.ctx(), editor_id, &mut output, cursor);
                                } else {
                                    tab.hybrid_press = None;
                                }
                            }
                            let galley = output.galley.clone();
                            egui_commonmark::paint_fills(
                                ui.painter(),
                                output.galley_pos - egui::vec2(galley.rect.left(), 0.0),
                                &galley,
                                &fills.borrow(),
                            );
                            let text = galley.job.text.as_str();
                            let key = refresh(ui, &mut tab.preview_cache, text, settings);
                            let info = collapsed
                                .borrow_mut()
                                .take()
                                .filter(|info| info.matches(text));
                            if let Some(info) = info {
                                let measured = measure.borrow();
                                let mut placement = hybrid_blocks::Placement::new(
                                    &output,
                                    &info,
                                    measured.layout(),
                                    text,
                                    pixels_per_point,
                                );
                                placement.paint(ui, rect, &mut tab.preview_cache, &viewer);
                                let (pressed, origin, down, pointer) = ui.input(|input| {
                                    (
                                        input.pointer.primary_pressed(),
                                        input.pointer.press_origin(),
                                        input.pointer.primary_down(),
                                        input.pointer.interact_pos(),
                                    )
                                });
                                if pressed {
                                    tab.hybrid_bar_drag = origin.and_then(|origin| {
                                        tab.hybrid_bars
                                            .iter()
                                            .find(|bar| bar.rect.contains(origin))
                                            .map(|bar| hybrid_blocks::BarDrag {
                                                bar: *bar,
                                                from: origin.x,
                                            })
                                    });
                                }
                                let bar_drag = tab.hybrid_bar_drag.filter(|_| down);
                                if let (Some(drag), Some(pointer)) = (bar_drag, pointer) {
                                    let offset = (drag.bar.offset
                                        + (pointer.x - drag.from) * drag.bar.ratio)
                                        .clamp(0.0, drag.bar.max_offset);
                                    ui.data_mut(|data| data.insert_temp(drag.bar.key, offset));
                                    ui.ctx().request_repaint();
                                }
                                if !down {
                                    tab.hybrid_bar_drag = None;
                                }
                                tab.hybrid_bars = placement.table_bars(rect.left());
                                let gesture = ui
                                    .input(|input| {
                                        let pos = input.pointer.press_origin()?;
                                        input
                                            .pointer
                                            .primary_pressed()
                                            .then_some((pos, input.modifiers))
                                    })
                                    .filter(|_| {
                                        let bleed = egui_commonmark::code_inset(ui).x;
                                        ui.rect_contains_pointer(
                                            output
                                                .response
                                                .response
                                                .rect
                                                .expand2(egui::vec2(bleed, 0.0)),
                                        )
                                    })
                                    .filter(|_| bar_drag.is_none());
                                let link = gesture
                                    .filter(|(_, modifiers)| modifiers.command)
                                    .and_then(|(pos, _)| placement.link_at(rect.left(), pos))
                                    .map(str::to_owned);
                                let copy = gesture
                                    .and_then(|(pos, _)| placement.copy_at(rect.left(), pos));
                                let press_at = gesture.map(|(pos, _)| pos);
                                let source_at = |pos| {
                                    let code = hybrid_blocks::CodeMetrics::new(ui);
                                    placement.source_at(rect.left(), pos, row_height, code)
                                };
                                let cursor_at =
                                    |byte: usize| CCursor::new(text[..byte].chars().count());
                                let remap = gesture
                                    .filter(|_| link.is_none() && copy.is_none())
                                    .and_then(|(pos, modifiers)| {
                                        let primary = cursor_at(source_at(pos)?);
                                        Some(match output.cursor_range {
                                            Some(range) if modifiers.shift => {
                                                CCursorRange::two(range.secondary, primary)
                                            }
                                            _ => CCursorRange::one(primary),
                                        })
                                    });
                                let remap = remap.or_else(|| {
                                    let pos = ui.input(|input| input.pointer.interact_pos())?;
                                    if tab.hybrid_press.is_some()
                                        || bar_drag.is_some()
                                        || !output.response.response.dragged()
                                    {
                                        return None;
                                    }
                                    let primary = cursor_at(source_at(pos)?);
                                    let range = output.cursor_range?;
                                    Some(CCursorRange::two(range.secondary, primary))
                                });
                                let dragging = remap.is_some() && press_at.is_none();
                                let paste = pastes
                                    .into_iter()
                                    .rfind(|(pos, _)| output.response.response.rect.contains(*pos))
                                    .map(|(pos, pasted)| {
                                        let byte = source_at(pos).unwrap_or_else(|| {
                                            let cursor = output
                                                .galley
                                                .cursor_from_pos(pos - output.galley_pos);
                                            char_to_byte(text, cursor.index.0)
                                        });
                                        (byte, pasted)
                                    });
                                let next = remap
                                    .or(output.cursor_range)
                                    .filter(|_| link.is_none() && copy.is_none());
                                if let Some(next) = next {
                                    let bytes = byte_range(text, &char_range(next));
                                    let (heights, _) =
                                        measured.heights(text, &info.segments, row_height);
                                    scroll_shift = placement.shift_for(
                                        &heights,
                                        bytes,
                                        ui.clip_rect().y_range(),
                                    );
                                }
                                below_shift = placement.below_shift();
                                let stale = placement.into_rendered().filter(|rendered| {
                                    measured.disagrees_with(rendered, pixels_per_point)
                                });
                                drop(measured);
                                let remeasured = stale.is_some();
                                if let Some(rendered) = stale {
                                    measure.borrow_mut().store(
                                        key,
                                        text,
                                        rendered,
                                        pixels_per_point,
                                    );
                                    ui.ctx().request_repaint();
                                }
                                if let Some(previous) =
                                    state.as_ref().filter(|_| bar_drag.is_some())
                                {
                                    restore_state(
                                        ui.ctx(),
                                        editor_id,
                                        &mut output,
                                        previous.clone(),
                                    );
                                }
                                let mut pasted = false;
                                if let Some((byte, insert)) =
                                    paste.filter(|_| tab.document.text() == text)
                                {
                                    tab.document.text_mut().insert_str(byte, &insert);
                                    pasted = true;
                                    let chars =
                                        text[..byte].chars().count() + insert.chars().count();
                                    let cursor = CCursorRange::one(CCursor::new(chars));
                                    place_cursor(ui.ctx(), editor_id, &mut output, cursor);
                                    ui.memory_mut(|memory| memory.request_focus(editor_id));
                                    ui.ctx().request_repaint();
                                }
                                let opened = link.is_some() || copy.is_some();
                                if let Some(code) = copy {
                                    ui.ctx().copy_text(code);
                                }
                                if let Some(url) = link {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                                }
                                if opened {
                                    if let Some(previous) = state.clone() {
                                        restore_state(ui.ctx(), editor_id, &mut output, previous);
                                    }
                                }
                                if let Some(cursor) = remap {
                                    if !dragging {
                                        tab.hybrid_press = press_at.map(|pos| (pos, cursor));
                                    }
                                    place_cursor(ui.ctx(), editor_id, &mut output, cursor);
                                    ui.ctx().request_repaint();
                                }
                                if std::mem::replace(&mut tab.hybrid_reveal, pasted) {
                                    if let Some(range) = output.cursor_range {
                                        let caret = output
                                            .galley
                                            .pos_from_cursor(range.primary)
                                            .translate(output.galley_pos.to_vec2());
                                        let caret = egui::Rect::from_min_size(
                                            caret.min,
                                            egui::vec2(
                                                caret.width(),
                                                caret.height().max(row_height),
                                            ),
                                        );
                                        ui.scroll_to_rect(caret, None);
                                    }
                                } else if remap.is_none() && !opened {
                                    let outside = output.cursor_range.is_some_and(|range| {
                                        let bytes = byte_range(text, &char_range(range));
                                        hybrid_blocks::shown_range(text, &info.segments, bytes)
                                            != info.shown
                                    });
                                    let keyboard = ui.input(|input| {
                                        input.events.iter().any(|event| {
                                            matches!(
                                                event,
                                                egui::Event::Key { pressed: true, .. }
                                                    | egui::Event::Text(_)
                                                    | egui::Event::Paste(_)
                                            )
                                        })
                                    });
                                    let estimated = !info.complete || remeasured;
                                    if (outside || estimated) && keyboard {
                                        tab.hybrid_reveal = true;
                                        ui.scroll_to_rect(ui.clip_rect(), None);
                                        ui.ctx().request_repaint();
                                    }
                                }
                                if !info.complete {
                                    ui.ctx().request_repaint();
                                }
                                shown = info.active_bytes();
                                let outline = hybrid_lines::outline(ui, &output.galley.job.text);
                                super::hybrid::paint_markers(ui, &output, &outline, shown.clone());
                                hybrid_media::paint(
                                    ui,
                                    &output,
                                    base_dir.as_deref(),
                                    &outline,
                                    shown.clone(),
                                );
                            }
                        }
                        if let Some(range) = output.cursor_range {
                            tab.cursor = range.primary.index.0;
                            if hybrid && selection != char_range(range) {
                                if ui.input(|input| input.pointer.primary_down()) {
                                    ui.ctx().request_discard("selection moved");
                                }
                                ui.ctx().request_repaint();
                            }
                        }
                        if output.response.is_pointer_button_down_on() {
                            scroll_while_selecting(ui);
                        }
                        super::editing::context_menu(&output.response, tab, lang);
                        let used = ui.min_rect();
                        parent.allocate_rect(used, egui::Sense::hover());
                        if margin > 0.0 {
                            let sides = [
                                egui::Rect::from_min_max(
                                    egui::pos2(outer.left(), used.top()),
                                    egui::pos2(used.left(), used.bottom()),
                                ),
                                egui::Rect::from_min_max(
                                    egui::pos2(used.right(), used.top()),
                                    egui::pos2(outer.right(), used.bottom()),
                                ),
                            ];
                            for side in sides {
                                if parent.allocate_rect(side, egui::Sense::click()).clicked() {
                                    parent.memory_mut(|m| m.request_focus(editor_id));
                                }
                            }
                        }
                        output
                    });
                    (gutter, out)
                })
                .inner;

            if scroll_shift.abs() > 0.01 {
                tab.hybrid_scroll = Some((out.state.clamped_offset().y + scroll_shift).max(0.0));
                ui.ctx().request_repaint();
            }
            if line_numbers {
                editor_chrome::paint_gutter(ui, gutter, out.inner_rect, &out.inner, &font, palette);
            }
            if let Some((rect, response)) = ruler {
                editor_chrome::Ruler {
                    rect,
                    response,
                    origin: out.inner.galley_pos.x,
                    viewport: out.inner_rect,
                    unit,
                    font: &font,
                    enabled: word_wrap,
                    palette,
                    lang,
                    column: &mut self.settings.wrap_column,
                }
                .show(ui);
            }

            let geom = PaneGeom::from_output(&out);
            ui.memory_mut(|m| m.data.insert_temp(geom_id, geom));
            tab.sync.editor.measure_rows(
                geom,
                &out.inner.galley,
                &measure.borrow().anchors,
                shown,
                below_shift,
            );
            tab.sync
                .set_editor_ratio(geom.ratio_for_offset(out.state.clamped_offset().y));
        });
        tab.hybrid_measure = measure.into_inner();
    }

    pub(super) fn preview_pane(&mut self, ui: &mut egui::Ui, target_ratio: Option<f32>) {
        let palette = self.settings.theme.palette();
        let (body, mono) = reading_fonts(
            ui.ctx(),
            self.settings.font.as_deref(),
            self.settings.font_size,
        );
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Body, body);
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Monospace, mono);
        let tab = &mut self.tabs[self.active_tab];
        let base = hybrid_media::image_uri(tab.document.path().and_then(|path| path.parent()), "");
        let geom_id = tab.editor_id.with("preview_geom");
        let frame = egui::Frame::new()
            .fill(palette.preview_bg)
            .inner_margin(egui::Margin::same(16));

        frame.show(ui, |ui| {
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(tab.editor_id.with("preview_scroll"))
                .auto_shrink([false, false]);

            let previous = ui.memory(|m| m.data.get_temp::<PaneGeom>(geom_id).unwrap_or_default());
            let scrolled = user_scrolled(ui, previous.rect, false);
            let target_ratio = tab
                .sync
                .target(ScrollOwner::Preview, scrolled, target_ratio);
            if let Some(ratio) = target_ratio {
                scroll = scroll.vertical_scroll_offset(previous.offset_for_ratio(ratio));
            }

            let out = scroll.show(ui, |ui| {
                let available = ui.available_width();
                ui.set_min_width(available);
                let (column, margin) = reading_column(ui, available);
                let (_, mut column_ui) = column_ui(ui, margin, column);
                let (_, layout) = preview_viewer(&column_ui, palette.syntax, &base, column)
                    .show_blocks(&mut column_ui, &mut tab.preview_cache, tab.document.text());
                ui.allocate_rect(column_ui.min_rect(), egui::Sense::hover());
                ui.add_space(PREVIEW_BOTTOM_PADDING);
                let selecting = ui
                    .ctx()
                    .plugin::<egui::text_selection::LabelSelectionState>()
                    .lock()
                    .has_selection();
                if selecting {
                    scroll_while_selecting(ui);
                }
                layout
            });

            let geom = PaneGeom::from_output(&out);
            ui.memory_mut(|m| m.data.insert_temp(geom_id, geom));
            let anchors = super::sync_scroll::anchors(&out.inner);
            tab.sync.preview.measure(
                geom,
                anchors.into_iter().chain(std::iter::once((
                    tab.document.text().len(),
                    out.inner.height,
                ))),
            );
            tab.sync
                .set_preview_ratio(geom.ratio_for_offset(out.state.clamped_offset().y));
        });
    }
}
