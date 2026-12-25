use std::ops::Range;
use std::path::Path;

use egui::load::{SizedTexture, TexturePoll};
use egui::text::LayoutJob;
use egui::{Color32, Image, Rect, Stroke, Ui, Vec2};
use egui_commonmark::QUOTE_BAR_INSET;
use pulldown_cmark::{Event, Parser, Tag};

use super::hybrid::{paint_quote_bar, reveal_lines, row_rect, section_piece};
use super::hybrid_lines::{Outline, Placed};

pub(super) fn image_uri(base_dir: Option<&Path>, destination: &str) -> String {
    if destination.contains("://") || destination.starts_with("data:") {
        return destination.to_owned();
    }
    let path = Path::new(destination);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base_dir.map_or_else(
            || std::env::current_dir().unwrap_or_default().join(path),
            |base| base.join(path),
        )
    };
    let path = std::path::absolute(&path).unwrap_or(path);
    let path = super::paths::normal(&path)
        .to_string_lossy()
        .replace('\\', "/");
    if path.starts_with("//") {
        format!("file:{path}")
    } else if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

fn images(source: &str, outline: &Outline) -> Vec<(Range<usize>, String)> {
    Parser::new_ext(source, egui_commonmark::parser_options())
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let Event::Start(Tag::Image { dest_url, .. }) = event else {
                return None;
            };
            let line_end = source[range.end..]
                .find('\n')
                .map_or(source.len(), |i| range.end + i);
            (!source[range.clone()].contains('\n')
                && outline.line_at(range.start)?.content == range.start
                && source[range.end..line_end].trim().is_empty())
            .then(|| (range, dest_url.into_string()))
        })
        .collect()
}

fn texture(ui: &Ui, uri: String, width: f32) -> Option<(SizedTexture, Vec2)> {
    let image = Image::from_uri(uri)
        .fit_to_original_size(1.0)
        .max_width(width.max(1.0));
    let available = egui::vec2(width.max(1.0), f32::INFINITY);
    let TexturePoll::Ready { texture } = image.load_for_size(ui.ctx(), available).ok()? else {
        return None;
    };
    let size = image.calc_size(available, Some(texture.size));
    (size.x.is_finite() && size.y.is_finite() && size.x > 0.0 && size.y > 0.0)
        .then_some((texture, size))
}

pub(super) fn layout(
    ui: &Ui,
    job: &mut LayoutJob,
    selection: Range<usize>,
    base_dir: Option<&Path>,
    outline: &mut Outline,
) {
    let selected = reveal_lines(&job.text, selection);
    let width = job.wrap.max_width.min(ui.available_width());
    let (edited, images): (Vec<_>, Vec<_>) = images(&job.text, outline)
        .into_iter()
        .filter_map(|(range, destination)| {
            let width = width - outline.line_at(range.start).map_or(0.0, |line| line.indent);
            texture(ui, image_uri(base_dir, &destination), width).map(|(_, size)| (range, size))
        })
        .partition(|(range, _)| range.end > selected.start && range.start < selected.end);
    for (range, size) in edited {
        if let Some(line) = outline.line_at_mut(range.start) {
            line.below = size.y;
        }
    }
    if images.is_empty() {
        return;
    }
    let mut sections = Vec::new();
    for section in &job.sections {
        let start = section.byte_range.start.0;
        let end = section.byte_range.end.0;
        let mut edges = vec![start, end];
        for (range, _) in &images {
            if start < range.start && range.start < end {
                edges.push(range.start);
            }
            if start < range.end && range.end < end {
                edges.push(range.end);
            }
        }
        edges.sort_unstable();
        for range in edges.windows(2).map(|pair| pair[0]..pair[1]) {
            let mut split = section_piece(section, range.clone());
            if let Some((_, size)) = images
                .iter()
                .find(|(image, _)| image.contains(&range.start))
            {
                split.format.color = Color32::TRANSPARENT;
                split.format.font_id.size = 0.1;
                split.format.line_height = Some(size.y);
                split.format.background = Color32::TRANSPARENT;
                split.format.underline = Stroke::NONE;
                split.format.strikethrough = Stroke::NONE;
            }
            sections.push(split);
        }
    }
    job.sections = sections;
}

pub(super) fn paint(
    ui: &Ui,
    output: &egui::text_edit::TextEditOutput,
    base_dir: Option<&Path>,
    outline: &Outline,
    active: Range<usize>,
) {
    let source = &output.galley.job.text;
    let clip = output.response.response.rect.intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(clip);
    for (range, destination) in images(source, outline) {
        if range.start < active.start || range.end > active.end {
            continue;
        }
        let format = output
            .galley
            .job
            .format_at_byte(egui::epaint::text::ByteIndex(range.start));
        let rendered = format.color == Color32::TRANSPARENT && format.font_id.size <= 0.1;
        let line = outline.line_at(range.start).cloned().unwrap_or_default();
        let width = output.galley.job.wrap.max_width.min(ui.available_width()) - line.indent;
        let Some((texture, mut size)) = texture(ui, image_uri(base_dir, &destination), width)
        else {
            continue;
        };
        let corner = if rendered {
            size *= format.line_height.unwrap_or(size.y) / size.y;
            row_rect(output, range.start).left_top()
        } else {
            egui::pos2(
                output.galley_pos.x + line.indent,
                row_rect(output, line.end(source)).bottom(),
            )
        };
        let rect = Rect::from_min_size(corner, size);
        let ends_here = |quote: &&Placed| {
            let rest = source.get(range.end..quote.range.end);
            quote.range.start < range.start && rest.is_some_and(|rest| rest.trim().is_empty())
        };
        if !rendered {
            for quote in outline.quotes.iter().filter(ends_here) {
                let y = egui::Rangef::new(
                    rect.top() - QUOTE_BAR_INSET,
                    rect.bottom() - QUOTE_BAR_INSET,
                );
                paint_quote_bar(ui, output.galley_pos.x + quote.x, y);
            }
        }
        if rect.intersects(clip) {
            painter.image(
                texture.id,
                rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::text::CCursor;

    use super::*;
    use crate::app::hybrid_lines::outline;

    fn found(source: &str) -> usize {
        let mut count = 0;
        egui::Context::default()
            .run_ui(egui::RawInput::default(), |ui| {
                count = images(source, &outline(ui, source)).len();
            })
            .drop_without_applying_deltas();
        count
    }

    fn image_context() -> egui::Context {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        ctx.include_bytes(
            "bytes://smoke.png",
            include_bytes!("../../assets/icon.png").as_slice(),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let mut ready = false;
            ctx.run_ui(egui::RawInput::default(), |ui| {
                ready = texture(ui, "bytes://smoke.png".to_owned(), 300.0).is_some();
            })
            .drop_without_applying_deltas();
            if ready {
                return ctx;
            }
            assert!(std::time::Instant::now() < deadline, "image did not load");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn document_relative_image_uri() {
        let base = std::env::temp_dir().join("mdweave images");
        let uri = image_uri(Some(&base), "smoke.png");
        assert!(uri.starts_with("file://"));
        assert!(uri.ends_with("/mdweave images/smoke.png"));
        assert_eq!(
            image_uri(Some(&base), "https://example.com/a.png"),
            "https://example.com/a.png"
        );
        let current = std::env::current_dir().unwrap();
        assert_eq!(
            image_uri(Some(Path::new("assets")), "smoke.png"),
            image_uri(Some(&current.join("assets")), "smoke.png")
        );
        assert_eq!(
            image_uri(Some(Path::new("")), "smoke.png"),
            image_uri(None, "smoke.png")
        );
    }

    #[test]
    fn image_layout_preserves_offsets_and_reveals_active_source() {
        let ctx = image_context();
        let source = "cursor\n![影像](bytes://smoke.png)\nafter";
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let make_job = || {
                LayoutJob::simple(
                    source.to_owned(),
                    egui::FontId::proportional(14.0),
                    Color32::WHITE,
                    300.0,
                )
            };
            let mut hidden = make_job();
            let mut outline = outline(ui, source);
            layout(ui, &mut hidden, 0..0, None, &mut outline);
            hidden.debug_sanity_check();
            assert_eq!(hidden.text, source);
            let marker = egui::epaint::text::ByteIndex(source.find("![").unwrap());
            assert_eq!(hidden.format_at_byte(marker).color, Color32::TRANSPARENT);
            assert!(hidden.format_at_byte(marker).line_height.unwrap() > 24.0);
            let mut active = make_job();
            layout(ui, &mut active, 8..8, None, &mut outline);
            assert_eq!(active.text, source);
            assert_eq!(active.format_at_byte(marker).color, Color32::WHITE);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn inline_and_fenced_images_keep_their_source_layout() {
        assert_eq!(found("before ![alt](a.png) after"), 0);
        assert_eq!(found("```md\n![alt](a.png)\n```\n"), 0);
        assert_eq!(found("  ![alt](a.png)\r\n"), 1);
        assert_eq!(found("- ![alt](a.png)\n  - > ![alt](a.png)\n"), 2);
    }

    #[test]
    fn image_overlay_paints_inside_reserved_row_and_keeps_source_editable() {
        let ctx = image_context();
        let mut source = "cursor\n![影像](bytes://smoke.png)\nafter".to_owned();
        let original = source.clone();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut layouter = |ui: &Ui, buffer: &dyn egui::TextBuffer, width| {
                let mut job = LayoutJob::simple(
                    buffer.as_str().to_owned(),
                    egui::FontId::proportional(14.0),
                    Color32::WHITE,
                    width,
                );
                let mut outline = outline(ui, buffer.as_str());
                layout(ui, &mut job, 0..0, None, &mut outline);
                ui.fonts_mut(|fonts| fonts.layout_job(job))
            };
            let edit = egui::TextEdit::multiline(&mut source)
                .min_size(egui::vec2(600.0, 400.0))
                .layouter(&mut layouter)
                .show(ui);
            let outline = outline(ui, &edit.galley.job.text);
            paint(ui, &edit, None, &outline, 0..usize::MAX);
            assert_eq!(edit.galley.job.text, original);
            let image = edit.galley.pos_from_cursor(CCursor::new(7));
            let after = edit.galley.pos_from_cursor(CCursor::new(
                original[..original.find("after").unwrap()].chars().count(),
            ));
            assert!(image.height() > 24.0);
            assert!(after.top() >= image.bottom());
        });
        let image = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) if mesh.vertices.len() == 4 => {
                Some((shape.clip_rect, mesh.calc_bounds()))
            }
            _ => None,
        });
        output.drop_without_applying_deltas();
        let (clip, bounds) = image.expect("image mesh");
        assert!(
            clip.contains_rect(bounds),
            "image must fit inside paint clip"
        );
        assert_eq!(source, original);
    }
}
