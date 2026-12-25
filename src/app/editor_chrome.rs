use egui::{Align2, FontId, Rect, Stroke};

use super::settings::MAX_WRAP_COLUMN;
use crate::i18n::{tr, Lang};
use crate::theme::Palette;

const GUTTER_PADDING: f32 = 8.0;

pub(super) fn wrap_width(word_wrap: bool, column: Option<usize>, width: f32, unit: f32) -> f32 {
    if word_wrap {
        column.map_or(width, |column| column as f32 * unit)
    } else {
        f32::INFINITY
    }
}

pub(super) fn gutter_width(ui: &egui::Ui, source: &str, font: &FontId) -> f32 {
    let lines = source.bytes().filter(|&byte| byte == b'\n').count() + 1;
    ui.fonts_mut(|fonts| {
        let digit = ('0'..='9')
            .map(|c| fonts.glyph_width(font, c))
            .fold(0.0, f32::max);
        (digit * (lines.ilog10() + 1) as f32).ceil() + 2.0 * GUTTER_PADDING
    })
}

pub(super) fn paint_gutter(
    ui: &egui::Ui,
    rect: Rect,
    viewport: Rect,
    output: &egui::text_edit::TextEditOutput,
    font: &FontId,
    palette: Palette,
) {
    let clip = Rect::from_x_y_ranges(rect.x_range(), viewport.y_range()).intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(rect, 0.0, palette.status_bg);
    painter.vline(
        rect.right() - 1.0,
        rect.y_range(),
        Stroke::new(1.0, palette.separator),
    );

    let mut line = 1;
    let mut first_row = true;
    for row in &output.galley.rows {
        let row_rect = row.rect().translate(output.galley_pos.to_vec2());
        if first_row && row_rect.bottom() >= clip.top() && row_rect.top() <= clip.bottom() {
            painter.text(
                egui::pos2(rect.right() - GUTTER_PADDING, row_rect.center().y),
                Align2::RIGHT_CENTER,
                line.to_string(),
                font.clone(),
                palette.status_fg,
            );
        }
        first_row = row.ends_with_newline;
        line += usize::from(row.ends_with_newline);
        if row_rect.top() > clip.bottom() {
            break;
        }
    }
}

pub(super) struct Ruler<'a> {
    pub rect: Rect,
    pub response: egui::Response,
    pub origin: f32,
    pub viewport: Rect,
    pub unit: f32,
    pub font: &'a FontId,
    pub enabled: bool,
    pub palette: Palette,
    pub lang: Lang,
    pub column: &'a mut Option<usize>,
}

impl Ruler<'_> {
    #[expect(clippy::too_many_lines)]
    pub(super) fn show(self, ui: &egui::Ui) {
        let Self {
            rect,
            response,
            origin,
            viewport,
            unit,
            font,
            enabled,
            palette,
            lang,
            column,
        } = self;
        let track = Rect::from_x_y_ranges(viewport.x_range(), rect.y_range());
        let response = if enabled {
            response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        } else {
            response
        };
        let response = response.on_hover_text(if enabled {
            tr(lang, "ruler.hint")
        } else {
            tr(lang, "view.word_wrap")
        });
        let drag_id = response.id.with("ruler_drag_origin");
        if response.drag_started() {
            ui.data_mut(|data| data.insert_temp(drag_id, (origin, unit)));
        }
        if enabled && (response.dragged() || response.clicked()) {
            if let Some(pointer) = response.interact_pointer_pos() {
                if pointer.x >= track.left() || response.dragged() {
                    let (origin, unit) = if response.dragged() {
                        ui.data(|data| data.get_temp::<(f32, f32)>(drag_id))
                            .unwrap_or((origin, unit))
                    } else {
                        (origin, unit)
                    };
                    *column = Some(
                        (((pointer.x - origin) / unit).round() as usize).clamp(1, MAX_WRAP_COLUMN),
                    );
                    ui.ctx().request_repaint();
                }
            }
        }
        if response.drag_stopped() || !enabled {
            ui.data_mut(|data| data.remove::<(f32, f32)>(drag_id));
        }
        response.context_menu(|ui| {
            if ui.button(tr(lang, "view.wrap_auto")).clicked() {
                *column = None;
                ui.ctx().request_repaint();
                ui.close();
            }
        });

        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 0.0, palette.status_bg);
        painter.hline(
            rect.x_range(),
            rect.bottom() - 1.0,
            Stroke::new(1.0, palette.separator),
        );
        let labels = painter.clone();
        let painter = painter.with_clip_rect(track.intersect(ui.clip_rect()));
        let foreground = if enabled {
            palette.status_fg
        } else {
            palette.separator
        };
        let first = ((track.left() - origin) / unit).floor().max(0.0) as usize;
        let last = ((track.right() - origin) / unit).ceil().max(0.0) as usize;
        for tick in first..=last {
            let x = origin + tick as f32 * unit;
            let major = tick % 10 == 0;
            let height = if major {
                9.0
            } else if tick % 5 == 0 {
                6.0
            } else {
                3.0
            };
            painter.vline(
                x,
                (rect.bottom() - height)..=rect.bottom(),
                Stroke::new(1.0, foreground),
            );
            if major {
                let label = if tick == 0 && x >= track.left() {
                    &labels
                } else {
                    &painter
                };
                label.text(
                    egui::pos2(x, rect.top() + 2.0),
                    Align2::CENTER_TOP,
                    tick.to_string(),
                    FontId::new(font.size * (10.0 / 14.0), font.family.clone()),
                    foreground,
                );
            }
        }
        let boundary = column.map_or(viewport.right() - 4.0, |column| {
            origin + column as f32 * unit
        });
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(boundary - 4.0, rect.top()),
                egui::pos2(boundary + 4.0, rect.top()),
                egui::pos2(boundary, rect.top() + 7.0),
            ],
            if enabled {
                palette.accent
            } else {
                palette.separator
            },
            Stroke::NONE,
        ));
    }
}
