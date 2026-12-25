use std::fmt::Write;

use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use super::tests::{central_frame, key, primary};

#[test]
fn heading_and_strong_styles() {
    use super::{tab::Tab, Document, ViewMode};
    use crate::theme::Theme;

    let source = "cursor\n\n# Title\n\n**Bold** normal and `inline`\n";
    for theme in [Theme::Light, Theme::Dark] {
        for mode in [ViewMode::Preview, ViewMode::Split, ViewMode::Hybrid] {
            let mut app = super::tests::editor();
            app.settings.theme = theme;
            app.settings.mode = mode;
            app.tabs[0] = Tab::new(Document::from_text(source));
            let ctx = egui::Context::default();
            crate::fonts::install_bold_family(&ctx);
            crate::fonts::install_cjk_fallback(&ctx);
            for frame in 0..3 {
                let output = central_frame(&mut app, &ctx, egui::vec2(1000.0, 600.0), vec![]);
                if frame == 2 {
                    let shapes: Vec<_> = output
                        .shapes
                        .iter()
                        .map(|shape| shape.shape.clone())
                        .collect();
                    let shapes = flatten(&shapes);
                    let scale = super::panes::preview_font_size(1.0);
                    for (label, size, line) in
                        [("Title", 28.0 * scale, 1.25), ("Bold", 14.0 * scale, 1.5)]
                    {
                        let text = shapes
                            .iter()
                            .find_map(|shape| match shape {
                                egui::Shape::Text(text) if text.galley.job.text == label => {
                                    Some(text)
                                }
                                _ => None,
                            })
                            .expect(label);
                        let byte = text.galley.job.text.find(label).unwrap();
                        let format = text
                            .galley
                            .job
                            .format_at_byte(egui::epaint::text::ByteIndex(byte));
                        assert!(
                            (format.font_id.size - size).abs() < 0.01,
                            "{theme:?} {mode:?} {label}: {format:?}"
                        );
                        assert!((format.line_height.unwrap() - size * line).abs() < 0.01);
                        assert_eq!(format.color, theme.strong());
                        assert!(
                            matches!(&format.font_id.family, egui::FontFamily::Name(name) if name.as_ref() == "Bold" || name.ends_with(":bold"))
                        );
                    }
                }
                output.drop_without_applying_deltas();
            }
        }
    }
}

#[test]
fn code_block_keeps_backend_line_height() {
    let shapes = render("normal\n\n```text\nblock\n```\n");
    let shapes = flatten(&shapes);
    let text = shapes
        .iter()
        .find_map(|shape| match shape {
            egui::Shape::Text(text) if text.galley.job.text == "block" => Some(text),
            _ => None,
        })
        .expect("code block");
    assert!(text
        .galley
        .job
        .sections
        .iter()
        .all(|section| section.format.line_height.is_none()));
}

fn render(source: &str) -> Vec<egui::Shape> {
    let ctx = egui::Context::default();
    egui_extras::install_image_loaders(&ctx);
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let uri = super::hybrid_media::image_uri(Some(&base), "icon.png");
    let scheme = super::hybrid_media::image_uri(Some(&base), "");
    if source.contains("![MdWeave icon]") {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let mut ready = false;
            ctx.run_ui(egui::RawInput::default(), |ui| {
                ready = matches!(
                    egui::Image::from_uri(&uri)
                        .load_for_size(ui.ctx(), egui::vec2(900.0, 900.0))
                        .expect("smoke image load"),
                    egui::load::TexturePoll::Ready { .. }
                );
            })
            .drop_without_applying_deltas();
            if ready {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "smoke image did not load"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let mut cache = CommonMarkCache::default();
    let output = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.set_clip_rect(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1000.0, 8000.0),
        ));
        ui.set_max_width(900.0);
        CommonMarkViewer::new()
            .default_implicit_uri_scheme(format!("{}/", scheme.trim_end_matches('/')))
            .show(ui, &mut cache, source);
    });
    let shapes = output
        .shapes
        .iter()
        .map(|shape| shape.shape.clone())
        .collect();
    output.drop_without_applying_deltas();
    shapes
}

#[test]
fn preview_smoke_fixture_renders_basic_markdown_features() {
    let source = include_str!("../../assets/markdown-smoke.md");
    let shapes = render(source);
    let flattened = flatten(&shapes);
    let texts: Vec<_> = flattened
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::Text(text) => Some(text),
            _ => None,
        })
        .collect();
    let text = |label: &str| {
        texts
            .iter()
            .find(|text| text.galley.job.text == label)
            .unwrap_or_else(|| panic!("missing {label}"))
    };
    for label in [
        "Markdown smoke check",
        "Inline formatting",
        "Setext heading",
        "Ordinary bullet",
        "Nested bullet",
        "Third level",
        "Feature",
        "Status",
        "Count",
        "A longer label",
        "Quoted text with ",
        "a link",
        "strikethrough",
        "7.",
        "8.",
        "3.",
        "4.",
        "9.",
    ] {
        text(label);
    }
    assert!(text("Nested bullet").pos.x > text("Ordinary bullet").pos.x);
    assert!(text("Third level").pos.x > text("Nested bullet").pos.x);
    assert!(text("strikethrough")
        .galley
        .job
        .sections
        .iter()
        .any(|section| section.format.strikethrough.width > 0.0));
    assert_eq!(
        text("a link").fallback_color,
        egui::Visuals::default().hyperlink_color
    );
    assert!(texts
        .iter()
        .any(|text| text.galley.job.text.contains("fn main()")));
    assert!(flattened
        .iter()
        .any(|shape| matches!(shape, egui::Shape::LineSegment { .. })));
    assert!(flattened
        .iter()
        .any(|shape| matches!(shape, egui::Shape::Rect(rect) if rect.brush.is_some())));
}

#[test]
fn hybrid_smoke() {
    let source = include_str!("../../assets/markdown-smoke.md");
    let ctx = egui::Context::default();
    crate::fonts::install_bold_family(&ctx);
    ctx.run_ui(egui::RawInput::default(), |ui| {
        let job = super::hybrid::layout(
            ui,
            source,
            0..0,
            crate::theme::Theme::Dark.palette(),
            1000.0,
        );
        assert_eq!(job.text, source);
        job.debug_sanity_check();
        let format = |label: &str| {
            job.format_at_byte(egui::epaint::text::ByteIndex(source.find(label).unwrap()))
        };
        assert!(format("Inline formatting").font_id.size > format("Move the caret").font_id.size);
        assert!(format("Setext heading").font_id.size > format("Move the caret").font_id.size);
        assert!(format("*italic*").font_id.size < 1.0);
        assert!(format("italic").italics);
        assert!(format("strikethrough").strikethrough.width > 0.0);
        assert!(format("a link").underline.width > 0.0);
        assert_eq!(
            format("fn main()").font_id.family,
            egui::FontFamily::Monospace
        );
        assert_eq!(format("| :------").color, egui::Color32::TRANSPARENT);
        assert_eq!(format("[ ] Incomplete").color, egui::Color32::TRANSPARENT);
        assert_eq!(format("---\n\n## Local").color, egui::Color32::TRANSPARENT);
    })
    .drop_without_applying_deltas();
}

#[test]
fn hybrid_rule_uses_editor_width() {
    let ctx = egui::Context::default();
    let palette = crate::theme::Theme::Dark.palette();
    let mut source = "cursor\n\n---\n\nafter".to_owned();
    let mut right = 0.0;
    let output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width| {
            let job = super::hybrid::layout(ui, text.as_str(), 0..0, palette, width);
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let edit = egui::TextEdit::multiline(&mut source)
            .frame(egui::Frame::NONE)
            .min_size(egui::vec2(600.0, 200.0))
            .layouter(&mut layouter)
            .show(ui);
        right = edit.response.response.rect.right();
        let outline = super::hybrid_lines::outline(ui, &edit.galley.job.text);
        super::hybrid::paint_markers(ui, &edit, &outline, 0..usize::MAX);
    });
    let full_width = output.shapes.iter().any(|shape| matches!(shape.shape, egui::Shape::LineSegment { points, .. } if (points[0].y - points[1].y).abs() < 0.1 && (points[1].x - right).abs() < 1.0));
    output.drop_without_applying_deltas();
    assert!(full_width);
}

#[test]
fn hybrid_tables_draw_rules_like_preview() {
    let source = hybrid_table_source();
    let (horizontal, vertical, borders, rules_x) = hybrid_table_shapes(&source, 0..0);
    assert!(horizontal >= 2, "{horizontal}");
    assert_eq!(vertical, 1, "{vertical}");
    assert_eq!(borders, 1);

    let longer = source.find("| Longer").unwrap();
    let (_, vertical, borders, revealed_x) = hybrid_table_shapes(&source, longer..longer);
    assert_eq!(borders, 1, "one frame for the rows above the revealed one");
    assert_eq!(vertical, 1);
    assert!(
        (rules_x[0] - revealed_x[0]).abs() < 0.5,
        "{rules_x:?} vs {revealed_x:?}"
    );

    let a = source.find("| A |").unwrap();
    let (_, vertical, borders, _) = hybrid_table_shapes(&source, a..a);
    assert_eq!(borders, 2);
    assert_eq!(vertical, 2);

    let delimiter = source.find("| ---").unwrap();
    let (_, _, borders, _) = hybrid_table_shapes(&source, delimiter..delimiter);
    assert_eq!(borders, 2);

    let bare = source
        .lines()
        .map(|line| {
            let line = line.strip_prefix("| ").unwrap_or(line);
            line.strip_suffix(" |").unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    assert!(bare.contains("Name | Value\n"), "{bare}");
    let (_, vertical, borders, bare_x) = hybrid_table_shapes(&bare, 0..0);
    assert_eq!((vertical, borders), (1, 1));
    assert!(
        (rules_x[0] - bare_x[0]).abs() < 0.5,
        "{rules_x:?} vs {bare_x:?}"
    );

    let short = "cursor

| Name | Value |
| --- | ---: |
| A |
| Longer | 22 |

after";
    let (horizontal, vertical, borders, _) = hybrid_table_shapes(short, 0..0);
    assert!(horizontal >= 2, "{horizontal}");
    assert_eq!((vertical, borders), (1, 1));
}

#[test]
fn hybrid_empty_cell_keeps_following_column_aligned() {
    use egui::epaint::text::cursor::CCursor;
    egui::__run_test_ui(|ui| {
        let source = "cursor\n\n| A | B | C |\n| --- | --- | --- |\n| x | y | z |\n|  |  | z |\n";
        let job =
            super::hybrid::layout(ui, source, 0..0, crate::theme::Theme::Dark.palette(), 900.0);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let left = |byte: usize| {
            galley
                .pos_from_cursor(CCursor::new(source[..byte].chars().count()))
                .left()
        };
        let first_z = source.find("| z |").unwrap() + 2;
        let second_z = source.rfind("| z |").unwrap() + 2;
        assert!(
            (left(first_z) - left(second_z)).abs() < 0.5,
            "{} vs {}",
            left(first_z),
            left(second_z)
        );
    });
}

fn hybrid_table_source() -> String {
    "cursor\n\n| Name | Value |\n| --- | ---: |\n| A | 1 |\n| Longer | 22 |\n\nafter".to_owned()
}

fn hybrid_table_shapes(
    source: &str,
    selection: std::ops::Range<usize>,
) -> (usize, usize, usize, Vec<f32>) {
    let ctx = egui::Context::default();
    let palette = crate::theme::Theme::Dark.palette();
    let mut source = source.to_owned();
    let mut rows = 0;
    let mut collapsed = false;
    let output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width| {
            let job = super::hybrid::layout(ui, text.as_str(), selection.clone(), palette, width);
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let edit = egui::TextEdit::multiline(&mut source)
            .frame(egui::Frame::NONE)
            .min_size(egui::vec2(600.0, 300.0))
            .layouter(&mut layouter)
            .show(ui);
        rows = edit.galley.rows.len();
        collapsed = edit.galley.rows.iter().any(|row| row.rect().height() < 1.0);
        let outline = super::hybrid_lines::outline(ui, &edit.galley.job.text);
        super::hybrid::paint_markers(ui, &edit, &outline, 0..usize::MAX);
    });
    let lines: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::LineSegment { points, .. } => Some(*points),
            _ => None,
        })
        .collect();
    let horizontal = lines
        .iter()
        .filter(|p| (p[0].y - p[1].y).abs() < 0.1)
        .count();
    let vertical: Vec<f32> = lines
        .iter()
        .filter(|p| (p[0].x - p[1].x).abs() < 0.1)
        .map(|p| p[0].x)
        .collect();
    let borders = output
        .shapes
        .iter()
        .filter(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(rect)
                if rect.stroke.width > 0.0 && rect.fill == egui::Color32::TRANSPARENT)
        })
        .count();
    output.drop_without_applying_deltas();
    assert!(rows >= 6, "{rows}");
    if selection.start == 0 {
        assert!(collapsed, "delimiter row must collapse");
    }
    (horizontal, vertical.len(), borders, vertical)
}

#[test]
fn preview_table_rules_reach_the_frame() {
    let source = "| Feature | Status | Count |\n|---|---|---|\n| Lists | Ready | 7 |\n| A longer label | Checked | 123 |\n| | | |\n| after | **x** | 1 |\n";
    let ctx = egui::Context::default();
    crate::fonts::install_bold_family(&ctx);
    let mut cache = CommonMarkCache::default();
    let mut frame = |ctx: &egui::Context| {
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_max_size(egui::vec2(800.0, 600.0));
            CommonMarkViewer::new().show(ui, &mut cache, source);
        })
    };
    frame(&ctx).drop_without_applying_deltas();
    frame(&ctx).drop_without_applying_deltas();
    let output = frame(&ctx);
    let shapes: Vec<_> = output.shapes.iter().map(|s| s.shape.clone()).collect();
    let shapes = flatten(&shapes);
    let lines: Vec<[egui::Pos2; 2]> = shapes
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::LineSegment { points, .. } => Some(*points),
            _ => None,
        })
        .collect();
    let horizontal: Vec<_> = lines
        .iter()
        .filter(|p| (p[0].y - p[1].y).abs() < 0.1)
        .collect();
    let vertical: Vec<_> = lines
        .iter()
        .filter(|p| (p[0].x - p[1].x).abs() < 0.1)
        .collect();
    assert_eq!(horizontal.len(), 4, "{horizontal:?}");
    assert_eq!(vertical.len(), 2, "{vertical:?}");
    let frame = shapes
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::Rect(rect) if rect.stroke.width > 0.0 => Some(rect.rect),
            _ => None,
        })
        .find(|rect| {
            lines
                .iter()
                .all(|p| rect.expand(1.0).contains(p[0]) && rect.expand(1.0).contains(p[1]))
        })
        .expect("table frame");
    for p in &horizontal {
        let (left, right) = (p[0].x.min(p[1].x), p[0].x.max(p[1].x));
        assert!((left - frame.left()).abs() <= 1.5, "{p:?} vs {frame:?}");
        assert!((right - frame.right()).abs() <= 1.5, "{p:?} vs {frame:?}");
    }
    for p in &vertical {
        let (top, bottom) = (p[0].y.min(p[1].y), p[0].y.max(p[1].y));
        assert!((top - frame.top()).abs() <= 1.5, "{p:?} vs {frame:?}");
        assert!((bottom - frame.bottom()).abs() <= 1.5, "{p:?} vs {frame:?}");
    }
    let mut ys: Vec<f32> = horizontal.iter().map(|p| p[0].y).collect();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(ys.windows(2).all(|w| w[1] - w[0] > 4.0), "{ys:?}");
    assert!(
        ys[0] > frame.top() && ys[ys.len() - 1] < frame.bottom(),
        "{ys:?} {frame:?}"
    );
    output.drop_without_applying_deltas();
}

pub(super) fn text_shape<'a>(
    shapes: &[&'a egui::Shape],
    label: &str,
) -> &'a egui::epaint::TextShape {
    shapes
        .iter()
        .find_map(|shape| match shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

#[test]
fn preview_paragraphs_keep_their_gap_after_quotes() {
    let gap = |source: &str| {
        let shapes = render(source);
        let flattened = flatten(&shapes);
        text_shape(&flattened, "B").pos.y - text_shape(&flattened, "A").pos.y
    };
    let expected = gap("p\n\nA\n\nB\n");
    for quote in [">", "> q", "> - item", "> > nested", "- item\n  >", "> # H"] {
        let actual = gap(&format!("p\n\n{quote}\n\nA\n\nB\n"));
        assert!(
            (actual - expected).abs() < 0.1,
            "{quote:?}: {actual} instead of {expected}"
        );
    }
}

#[test]
fn preview_inline_code_sits_on_the_text_baseline() {
    let shapes = render("plain `code` text\n\n- `item` tail\n\n| cell `mono` |\n|---|\n");
    let flattened = flatten(&shapes);
    let baseline = |label: &str| {
        let text = text_shape(&flattened, label);
        let row = &text.galley.rows[0];
        text.pos.y + row.pos.y + row.glyphs[0].pos.y
    };
    for (code, body) in [("code", "plain "), ("item", " tail"), ("mono", "cell ")] {
        assert!(
            (baseline(code) - baseline(body)).abs() <= 1.0,
            "{code}: {} vs {}",
            baseline(code),
            baseline(body)
        );
    }
}

#[test]
fn hybrid_focused_blocks_keep_the_following_block_in_place() {
    let long = "x".repeat(180);
    for (source, focus) in [
        (
            format!("intro\n\n```rust\nfn main() {{}}\nlet long = \"{long}\";\n```\n\nafter\n"),
            "fn main",
        ),
        (
            "intro\r\n\r\n```rust\r\nalpha\r\nbeta\r\n```\r\n\r\nafter\r\n".to_owned(),
            "alpha",
        ),
        ("intro\n\n    alpha\n    beta\n\nafter\n".to_owned(), "beta"),
        ("intro\n\n## Heading\n\nafter\n".to_owned(), "Heading"),
        ("# First\n\nafter\n".to_owned(), "First"),
        ("intro\n\nparagraph\n\nafter\n".to_owned(), "paragraph"),
        ("intro\n\n```\n```\n\nafter\n".to_owned(), "```"),
        (
            "intro\n\n```rust\nalpha\n```\n\nafter\n".to_owned(),
            "alpha",
        ),
    ] {
        let top = |mode, cursor| {
            let shapes = central_shapes(mode, &source, cursor, 1.0);
            text_shape(&flatten(&shapes), "after").pos.y
        };
        let rendered = top(super::ViewMode::Preview, 0);
        let focused = top(super::ViewMode::Hybrid, source.find(focus).unwrap());
        assert!(
            (focused - rendered).abs() <= 1.0,
            "{focus}: {rendered} -> {focused}"
        );
    }
}

pub(super) fn flatten(shapes: &[egui::Shape]) -> Vec<&egui::Shape> {
    let mut flattened = Vec::new();
    for shape in shapes {
        if let egui::Shape::Vec(children) = shape {
            flattened.extend(flatten(children));
        } else {
            flattened.push(shape);
        }
    }
    flattened
}

#[test]
fn preview_tasks_suppress_only_their_own_unordered_bullets() {
    for source in [
        "- ordinary\n- [ ] unchecked\n- [x] checked\n- ordinary again\n",
        "- ordinary\n\n- [ ] unchecked\n\n- [x] checked\n\n- ordinary again\n",
        "> - ordinary\n> - [ ] unchecked\n> - [x] checked\n> - ordinary again\n",
    ] {
        let shapes = render(source);
        let flattened = flatten(&shapes);
        let bullets = flattened
            .iter()
            .filter(|shape| matches!(shape, egui::Shape::Circle(_)))
            .count();
        assert_eq!(bullets, 2, "{source}");
        let checks = flattened
            .iter()
            .filter(|shape| matches!(shape, egui::Shape::Rect(_)))
            .count();
        assert!(checks >= 2, "{source}");
        if source.starts_with('>') {
            assert_eq!(
                flattened
                    .iter()
                    .filter(|shape| matches!(shape, egui::Shape::LineSegment { .. }))
                    .count(),
                1
            );
        }
    }
}

#[test]
fn preview_nested_tasks() {
    let shapes = render("- parent\n  - [ ] child\n  - sibling\n- [x] complete\n\n7. [ ] ordered task\n1. next\n\n   3. nested\n   1. nested next\n1. last\n");
    let flattened = flatten(&shapes);
    assert_eq!(
        flattened
            .iter()
            .filter(|shape| matches!(shape, egui::Shape::Circle(_)))
            .count(),
        2
    );
    let labels: Vec<_> = flattened
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    for number in ["7.", "8.", "3.", "4.", "9."] {
        assert!(labels.contains(&number), "missing {number}: {labels:?}");
    }
}

#[test]
fn preview_nested_quotes_keep_outer_tail_inside_the_outer_border() {
    for source in [
        "> outer\n> > inner\n> outer tail\n\noutside\n",
        "> outer\n> > inner\n> > > deepest\n>\n> outer tail\n\noutside\n",
    ] {
        let shapes = render(source);
        let flattened = flatten(&shapes);
        let borders: Vec<_> = flattened
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::LineSegment { points, .. }
                    if (points[0].x - points[1].x).abs() < 0.1 =>
                {
                    Some(points)
                }
                _ => None,
            })
            .collect();
        let outer = borders
            .iter()
            .min_by(|a, b| a[0].x.total_cmp(&b[0].x))
            .expect("outer quote border");
        let text = |label| text_shape(&flattened, label);
        let tail = text("outer tail");
        let tail_y = tail.pos.y + tail.galley.size().y / 2.0;
        assert!(
            outer[0].y < tail_y && tail_y < outer[1].y,
            "outer border {outer:?} excludes tail at {tail_y}: {source}"
        );
        assert!(text("outside").pos.y > outer[1].y);
        if source.contains(">\n> outer tail") {
            assert!((tail.pos.x - text("outer").pos.x).abs() < 0.1);
        }
    }
}

#[test]
fn preview_mixed_nesting() {
    let shapes = render("> outer\n>\n> - parent\n>\n>   > inner\n>   >\n>   > inner tail\n>\n>   parent tail\n> - sibling\n>\n> outer tail\n\noutside\n");
    let flattened = flatten(&shapes);
    let text = |label| text_shape(&flattened, label);
    let mut borders: Vec<_> = flattened
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::LineSegment { points, .. } if (points[0].x - points[1].x).abs() < 0.1 => {
                Some(points)
            }
            _ => None,
        })
        .collect();
    borders.sort_by(|a, b| a[0].x.total_cmp(&b[0].x));
    assert_eq!(borders.len(), 2);
    let outer = borders[0];
    let inner = borders[1];
    for label in [
        "outer",
        "parent",
        "inner",
        "inner tail",
        "parent tail",
        "sibling",
        "outer tail",
    ] {
        let row = text(label);
        let center = row.pos.y + row.galley.size().y / 2.0;
        assert!(
            outer[0].y < center && center < outer[1].y,
            "outer border excludes {label}"
        );
    }
    for label in ["inner", "inner tail"] {
        let row = text(label);
        let center = row.pos.y + row.galley.size().y / 2.0;
        assert!(
            inner[0].y < center && center < inner[1].y,
            "inner border excludes {label}"
        );
    }
    assert!(inner[0].y > text("parent").pos.y + text("parent").galley.size().y);
    assert!(text("inner tail").pos.y > text("inner").pos.y);
    assert!(text("parent tail").pos.y > inner[1].y);
    assert!(text("sibling").pos.y > text("parent tail").pos.y);
    assert!(text("outer tail").pos.y > text("sibling").pos.y);
    assert!(text("outside").pos.y > outer[1].y);
    assert!((text("outer").pos.x - text("outer tail").pos.x).abs() < 0.1);
    assert!((text("parent").pos.x - text("parent tail").pos.x).abs() < 0.1);
    assert!((text("parent").pos.x - text("sibling").pos.x).abs() < 0.1);
    assert!(text("inner").pos.x > text("parent").pos.x);
    assert_eq!(
        flattened
            .iter()
            .filter(|shape| matches!(shape, egui::Shape::Circle(_)))
            .count(),
        2
    );
}

#[test]
#[expect(clippy::too_many_lines)]
fn preview_cached_lists() {
    use egui_commonmark::CommonMarkScrollOptions;
    use egui_commonmark_backend::misc::viewer_cache;

    let mut source = String::new();
    for section in 0..24 {
        writeln!(source, "section {section}\n").unwrap();
        for item in 0..18 {
            writeln!(source, "- ordinary {section}:{item}\n- [ ] unchecked {section}:{item}\n- [x] checked {section}:{item}").unwrap();
        }
        source.push_str("\n7. [ ] ordered 7\n1. ordered 8\n1. [x] ordered 9\n\nafter list\n\n");
    }
    let ctx = egui::Context::default();
    let id = egui::Id::unique("viewport-task-regression");
    let mut cache = CommonMarkCache::default();
    let mut task_rows = 0;
    let mut ordinary_rows = 0;
    let mut ordered_rows = 0;
    let mut max_offset = 0.0f32;
    for frame in 0..70 {
        if frame > 1 {
            viewer_cache(&mut cache, &id).set_scroll_delta(egui::vec2(0.0, -210.0));
        }
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(720.0, 320.0),
                )),
                time: Some(f64::from(frame) * 0.25),
                ..Default::default()
            },
            |ui| {
                CommonMarkViewer::new().show_scrollable(
                    id,
                    ui,
                    &mut cache,
                    &CommonMarkScrollOptions::default().viewport_cache(true),
                    &source,
                );
            },
        );
        let shapes: Vec<_> = output
            .shapes
            .iter()
            .map(|shape| shape.shape.clone())
            .collect();
        let flattened = flatten(&shapes);
        let circles: Vec<_> = flattened
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Circle(circle) => Some(circle),
                _ => None,
            })
            .collect();
        let texts: Vec<_> = flattened
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        if frame > 1 {
            for row in &texts {
                let label = row.galley.job.text.as_str();
                let center_y = row.pos.y + row.galley.size().y / 2.0;
                if !(24.0..290.0).contains(&center_y) {
                    continue;
                }
                let bullet = circles.iter().any(|circle| {
                    (circle.center.y - center_y).abs() < 3.0 && circle.center.x < row.pos.x
                });
                if label.starts_with("ordinary ") {
                    ordinary_rows += 1;
                    assert!(
                        bullet,
                        "missing ordinary bullet for {label} in frame {frame}"
                    );
                } else if label.starts_with("unchecked ") || label.starts_with("checked ") {
                    task_rows += 1;
                    assert!(!bullet, "extra task bullet for {label} in frame {frame}");
                } else if let Some(number) = label.strip_prefix("ordered ") {
                    ordered_rows += 1;
                    assert!(!bullet, "unordered bullet on {label}");
                    assert!(
                        texts
                            .iter()
                            .any(|marker| marker.galley.job.text == format!("{number}.")
                                && (marker.pos.y + marker.galley.size().y / 2.0 - center_y).abs()
                                    < 1.0),
                        "missing ordered marker for {label}"
                    );
                }
            }
        }
        output.drop_without_applying_deltas();
        let vc = viewer_cache(&mut cache, &id);
        assert!(vc.page_size.is_some());
        assert!(vc.split_points.len() > 24);
        max_offset = max_offset.max(vc.search_cache.last_viewport_top_y);
    }
    assert!(max_offset > 5000.0, "viewport did not scroll: {max_offset}");
    assert!(task_rows > 100, "only checked {task_rows} visible tasks");
    assert!(
        ordinary_rows > 50,
        "only checked {ordinary_rows} visible ordinary items"
    );
    assert!(
        ordered_rows > 5,
        "only checked {ordered_rows} visible ordered items"
    );
}

pub(super) fn pin_caret(ctx: &egui::Context, app: &mut super::MdWeave, cursor: usize) {
    let tab = &mut app.tabs[0];
    let chars = tab.document.text()[..cursor].chars().count();
    tab.cursor = chars;
    let mut state = egui::text_edit::TextEditState::default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(chars),
        )));
    state.store(ctx, tab.editor_id);
}

pub(super) fn central_shapes(
    mode: super::ViewMode,
    source: &str,
    cursor: usize,
    pixels_per_point: f32,
) -> Vec<egui::Shape> {
    use super::{tab::Tab, Document};

    let mut app = super::tests::editor();
    app.settings.mode = mode;
    app.tabs[0] = Tab::new(Document::from_text(source));
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(pixels_per_point);
    crate::fonts::install_bold_family(&ctx);
    crate::fonts::install_cjk_fallback(&ctx);
    pin_caret(&ctx, &mut app, cursor);
    let mut shapes = Vec::new();
    for frame in 0..4 {
        let output = central_frame(&mut app, &ctx, egui::vec2(1027.3, 1400.0), vec![]);
        if frame == 3 {
            shapes = visible_shapes(&output.shapes);
        }
        output.drop_without_applying_deltas();
    }
    shapes
}

fn visible_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Shape> {
    let mut visible = Vec::new();
    for clipped in shapes {
        for shape in flatten(std::slice::from_ref(&clipped.shape)) {
            let bounds = shape.visual_bounding_rect();
            let shown = clipped.clip_rect.intersect(bounds.expand(0.01));
            if bounds.is_finite() && shown.width() > 0.0 && shown.height() > 0.0 {
                visible.push(shape.clone());
            }
        }
    }
    visible
}

fn shape_key(shape: &egui::Shape) -> Option<String> {
    let r = |v: f32| (v * 100.0).round() / 100.0;
    match shape {
        egui::Shape::Text(text) => Some(format!(
            "text {:?} at {},{} color {:?} {:?} underline {:?} opacity {} formats {:?}",
            text.galley.job.text,
            r(text.pos.x),
            r(text.pos.y),
            text.fallback_color,
            text.override_text_color,
            text.underline,
            r(text.opacity_factor),
            text.galley
                .job
                .sections
                .iter()
                .map(|section| &section.format)
                .collect::<Vec<_>>()
        )),
        egui::Shape::Circle(circle) => Some(format!(
            "circle {},{} r{} fill {:?} stroke {:?}",
            r(circle.center.x),
            r(circle.center.y),
            r(circle.radius),
            circle.fill,
            circle.stroke
        )),
        egui::Shape::Rect(rect) => Some(format!(
            "rect {},{} {},{} corners {:?} fill {:?} stroke {:?} {:?}",
            r(rect.rect.min.x),
            r(rect.rect.min.y),
            r(rect.rect.max.x),
            r(rect.rect.max.y),
            rect.corner_radius,
            rect.fill,
            rect.stroke,
            rect.stroke_kind
        )),
        egui::Shape::LineSegment { points, stroke } => Some(format!(
            "line {},{} {},{} stroke {:?}",
            r(points[0].x),
            r(points[0].y),
            r(points[1].x),
            r(points[1].y),
            stroke
        )),
        _ => None,
    }
}

fn shape_differences(expected: &[String], actual: &[String]) -> (Vec<String>, Vec<String>) {
    let mut counts = std::collections::HashMap::<&str, isize>::new();
    for key in actual {
        *counts.entry(key).or_default() += 1;
    }
    let mut missing = Vec::new();
    for key in expected {
        let count = counts.entry(key).or_default();
        if *count > 0 {
            *count -= 1;
        } else {
            missing.push(key.clone());
        }
    }
    let extra = counts
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(key, count)| format!("{count}x {key}"))
        .collect();
    (missing, extra)
}

fn shape_top(shape: &egui::Shape) -> f32 {
    shape.visual_bounding_rect().top()
}

#[test]
fn hybrid_renders_unedited_blocks_exactly_like_preview() {
    let source = "# Heading One\n\nPlain paragraph with **bold**, *italic*, `inline code` and a [link](https://example.com). 中文段落混合 English text.\n\n## Heading Two\n\n- Bullet one\n- Bullet two with **bold**\n  - Nested bullet\n1. First\n2. Second\n- [ ] Todo item\n- [x] Done item\n\n> A block quote line\n> continues here.\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n| Feature | Status | Count |\n|---|---|---|\n| Lists | Ready | 7 |\n| A longer label | Checked | 123 |\n\n### Heading Three\n\n---\n\nLast paragraph.\n";
    for pixels_per_point in [1.0, 1.75] {
        let preview = central_shapes(super::ViewMode::Preview, source, 0, pixels_per_point);
        let hybrid = central_shapes(
            super::ViewMode::Hybrid,
            source,
            source.len() - 2,
            pixels_per_point,
        );
        let preview = flatten(&preview);
        let hybrid = flatten(&hybrid);
        let last = preview
            .iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == "Last paragraph." => {
                    Some(text.pos.y)
                }
                _ => None,
            })
            .expect("last paragraph");
        let region = |shapes: &[&egui::Shape]| -> Vec<String> {
            shapes
                .iter()
                .filter(|shape| shape_top(shape) < last - 30.0)
                .filter(|shape| shape.visual_bounding_rect().left() > 1.0)
                .filter(|shape| !matches!(shape, egui::Shape::Text(text) if text.galley.job.text == source))
                .filter_map(|shape| shape_key(shape))
                .collect()
        };
        let (expected, actual) = (region(&preview), region(&hybrid));
        assert!(
            expected.len() > 40,
            "only {} shapes compared",
            expected.len()
        );
        let (missing, extra) = shape_differences(&expected, &actual);
        assert!(
            missing.is_empty() && extra.is_empty(),
            "ppp {pixels_per_point}: Preview shapes Hybrid draws differently:\n{}\nextra in Hybrid:\n{}",
            missing.join("\n"),
            extra.join("\n")
        );
    }
}

#[test]
fn hybrid_blocks_below_the_edited_one_are_preview_shifted_by_whole_pixels() {
    let source = "# Heading One\n\nParagraph with **bold** and `code`.\n\n- Bullet one\n  - Nested bullet\n- [x] Done item\n\n> Quote\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\nLast paragraph.\n";
    for pixels_per_point in [1.0, 1.75] {
        let preview = central_shapes(super::ViewMode::Preview, source, 0, pixels_per_point);
        let hybrid = central_shapes(super::ViewMode::Hybrid, source, 2, pixels_per_point);
        let (preview, hybrid) = (flatten(&preview), flatten(&hybrid));
        let text_y = |shapes: &[&egui::Shape], wanted: &str| {
            shapes.iter().find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == wanted => Some(text.pos.y),
                _ => None,
            })
        };
        assert!(
            hybrid.iter().any(
                |shape| matches!(shape, egui::Shape::Text(text) if text.galley.job.text == source)
            ),
            "source galley"
        );
        assert!(
            text_y(&hybrid, "Heading One").is_none(),
            "the edited heading shows its source, not a rendering"
        );
        let start = text_y(&preview, "Paragraph with ").expect("paragraph");
        let shift = text_y(&hybrid, "Paragraph with ").expect("hybrid paragraph") - start;
        let device = shift * pixels_per_point;
        assert!(
            (device - device.round()).abs() < 0.01,
            "shift {shift} at {pixels_per_point}"
        );
        let below = |shapes: &[&egui::Shape], shift: f32| -> Vec<String> {
            shapes
                .iter()
                .map(|shape| {
                    let mut shape = (*shape).clone();
                    shape.translate(egui::vec2(0.0, -shift));
                    shape
                })
                .filter(|shape| shape_top(shape) > start - 10.0)
                .filter(|shape| shape.visual_bounding_rect().left() > 20.0)
                .filter(|shape| !matches!(shape, egui::Shape::Text(text) if text.galley.job.text == source))
                .filter_map(|shape| shape_key(&shape))
                .collect()
        };
        let (expected, actual) = (below(&preview, 0.0), below(&hybrid, shift));
        assert!(
            expected.len() > 15,
            "only {} shapes compared",
            expected.len()
        );
        let (missing, extra) = shape_differences(&expected, &actual);
        assert!(
            missing.is_empty() && extra.is_empty(),
            "ppp {pixels_per_point}: shapes below the edited block differ (shift {shift}):\n{}\nextra in Hybrid:\n{}",
            missing.join("\n"),
            extra.join("\n")
        );
    }
}

#[test]
fn hybrid_active_table_border_is_not_clipped() {
    let source = "Intro\n\n| Feature | Status |\n|---|---|\n| Lists | Ready |\n| Tables | Checked |\n\nAfter\n";
    let cursor = source.find("Feature").unwrap() + 2;
    for pixels_per_point in [1.0, 1.75] {
        let mut app = super::tests::editor();
        app.settings.mode = super::ViewMode::Hybrid;
        app.tabs[0] = super::tab::Tab::new(super::Document::from_text(source));
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(pixels_per_point);
        crate::fonts::install_bold_family(&ctx);
        pin_caret(&ctx, &mut app, cursor);
        let mut state = egui::text_edit::TextEditState::load(&ctx, app.tabs[0].editor_id).unwrap();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(1),
                egui::text::CCursor::new(cursor),
            )));
        state.store(&ctx, app.tabs[0].editor_id);
        let mut frame_shapes = Vec::new();
        for frame in 0..4 {
            let output = central_frame(&mut app, &ctx, egui::vec2(1027.3, 900.0), vec![]);
            if frame == 3 {
                frame_shapes = output.shapes.clone();
            }
            output.drop_without_applying_deltas();
        }
        assert!(
            !frame_shapes.iter().any(|clipped| matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.job.text == "Feature")),
            "ppp {pixels_per_point}: the edited table must show its source"
        );
        let header_y = frame_shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with("Intro") => {
                    let row = text
                        .galley
                        .rows
                        .iter()
                        .position(|row| row.glyphs.iter().any(|glyph| glyph.chr == 'L'))?;
                    Some(text.pos.y + text.galley.rows[row].pos.y)
                }
                _ => None,
            })
            .expect("source galley with the table header");
        let (rect, clip) = frame_shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.stroke.width > 0.0
                        && (0.0..8.0).contains(&(header_y - rect.rect.top()))
                        && rect.rect.width() > 100.0 =>
                {
                    Some((rect.clone(), clipped.clip_rect))
                }
                _ => None,
            })
            .expect("table frame");
        assert_eq!(rect.stroke_kind, egui::StrokeKind::Inside);
        assert!(
            clip.left() <= rect.rect.left() && rect.rect.right() <= clip.right(),
            "ppp {pixels_per_point}: frame {:?} clipped by {clip:?}",
            rect.rect
        );
    }
}

#[test]
fn hybrid_click_on_rendered_block_edits_it_in_place() {
    use egui::epaint::text::cursor::CCursor;

    let filler = (0..30)
        .map(|i| format!("Filler paragraph {i}.\n\n"))
        .collect::<Vec<_>>()
        .concat();
    let source = format!(
        "# Heading One\n\nFirst paragraph here.\n\nSecond paragraph with target word.\n\n{filler}"
    );
    let mut app = super::tests::editor();
    app.settings.mode = super::ViewMode::Hybrid;
    app.tabs[0] = super::tab::Tab::new(super::Document::from_text(&source));
    let ctx = egui::Context::default();
    crate::fonts::install_bold_family(&ctx);
    pin_caret(&ctx, &mut app, 2);
    let mut run = |events: Vec<egui::Event>| {
        let mut output = central_frame(&mut app, &ctx, egui::vec2(1000.0, 500.0), events);
        let shapes = std::mem::take(&mut output.shapes);
        output.drop_without_applying_deltas();
        shapes
    };
    let source_row_top = |shapes: &[egui::epaint::ClippedShape], needle: &str| {
        shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("# Heading One") => {
                let chars = text.galley.job.text[..text.galley.job.text.find(needle)?]
                    .chars()
                    .count();
                Some(text.pos.y + text.galley.pos_from_cursor(CCursor::new(chars)).top())
            }
            _ => None,
        })
    };
    let mut shapes = Vec::new();
    for _ in 0..4 {
        shapes = run(Vec::new());
    }
    let label = "Second paragraph with target word.";
    let rendered = shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some(text.clone()),
            _ => None,
        })
        .expect("rendered paragraph");
    let before = source_row_top(&shapes, label).expect("collapsed row");
    let target = label.find("target").unwrap() + 2;
    let pos = rendered.pos
        + rendered
            .galley
            .pos_from_cursor(CCursor::new(target))
            .center()
            .to_vec2();
    let button = |pressed| primary(pos, pressed);
    run(vec![egui::Event::PointerMoved(pos), button(true)]);
    run(vec![button(false)]);
    for _ in 0..4 {
        shapes = run(Vec::new());
    }
    let caret = app.tabs[0].cursor;
    let expected = source[..source.find("target").unwrap()].chars().count() + 2;
    assert!(
        caret.abs_diff(expected) <= 1,
        "caret {caret}, expected about {expected}"
    );
    assert!(!shapes.iter().any(|clipped| match &clipped.shape {
        egui::Shape::Text(text) if text.galley.job.text == label => {
            clipped
                .clip_rect
                .intersect(text.visual_bounding_rect())
                .height()
                > 0.0
        }
        _ => false,
    }));
    let after = source_row_top(&shapes, label).expect("source row");
    assert!(
        (after - before).abs() <= 1.0,
        "moved from {before} to {after}"
    );
}

fn hybrid_frames(
    ctx: &egui::Context,
    app: &mut super::MdWeave,
    batches: Vec<Vec<egui::Event>>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut shapes = Vec::new();
    for events in batches {
        let mut output = central_frame(app, ctx, egui::vec2(1000.0, 500.0), events);
        shapes = std::mem::take(&mut output.shapes);
        output.drop_without_applying_deltas();
    }
    shapes
}

fn hybrid_app(source: &str, caret: usize) -> (egui::Context, super::MdWeave) {
    let mut app = super::tests::editor();
    app.settings.mode = super::ViewMode::Hybrid;
    app.tabs[0] = super::tab::Tab::new(super::Document::from_text(source));
    app.tabs[0].focus_editor = false;
    let ctx = egui::Context::default();
    crate::fonts::install_bold_family(&ctx);
    pin_caret(&ctx, &mut app, caret);
    (ctx, app)
}

#[test]
fn hybrid_click_on_rendered_code_block_focuses_the_editor() {
    use egui::epaint::text::cursor::CCursor;

    let source = "Intro paragraph.\n\n```\nlet answer = 42;\nlet other = 7;\n```\n\nAfter.\n";
    let code_start = source.find("```\n").unwrap() + 4;
    for (line, text_line) in ["let answer = 42;", "let other = 7;"].iter().enumerate() {
        let (ctx, mut app) = hybrid_app(source, 2);
        let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
        let code = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with("let answer") => {
                    let chars = text.galley.job.text
                        [..text.galley.job.text.find(text_line).unwrap()]
                        .chars()
                        .count();
                    let at = text.galley.pos_from_cursor(CCursor::new(chars + 4));
                    Some(text.pos + at.center().to_vec2() + egui::vec2(1.0, 0.0))
                }
                _ => None,
            })
            .expect("rendered code block");
        hybrid_frames(&ctx, &mut app, press(code, egui::Modifiers::NONE));
        let editor = app.tabs[0].editor_id;
        assert_eq!(
            ctx.memory(egui::Memory::focused),
            Some(editor),
            "the document editor has focus"
        );
        let line_start = source.find(text_line).unwrap();
        let caret = app.tabs[0].cursor;
        assert!(
            caret.abs_diff(line_start + 4) <= 1,
            "line {line}: caret {caret}, expected about {} (code starts at {code_start})",
            line_start + 4
        );
    }
}

#[test]
fn hybrid_wheel_scrolls_over_rendered_blocks() {
    let filler = (0..60)
        .map(|i| format!("Paragraph number {i}.\n\n"))
        .collect::<Vec<_>>()
        .concat();
    let (ctx, mut app) = hybrid_app(&filler, 2);
    let first = |shapes: &[egui::epaint::ClippedShape]| {
        shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Paragraph number 8." => {
                Some(text.pos.y)
            }
            _ => None,
        })
    };
    let before = first(&hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4])).expect("paragraph 8");
    let pos = egui::pos2(500.0, 300.0);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -120.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    };
    let mut batches = vec![vec![egui::Event::PointerMoved(pos), wheel]];
    batches.extend(std::iter::repeat_n(Vec::new(), 30));
    let after = first(&hybrid_frames(&ctx, &mut app, batches)).expect("paragraph 8 after");
    assert!(after < before - 50.0, "did not scroll: {before} -> {after}");
}

#[test]
fn hybrid_edited_block_starts_where_its_rendering_would() {
    let source = "# Heading One\n\nPlain paragraph.\n\n- Bullet one\n  - Nested\n1. First\n- [x] Done\n\n> A quote\n> continues.\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n| Feature | Status |\n|---|---|\n| Lists | Ready |\n| Longer | Checked |\n\n### Heading Three\n\nLast.\n";
    for pixels_per_point in [1.0, 1.75] {
        let preview = central_shapes(super::ViewMode::Preview, source, 0, pixels_per_point);
        let caret = source.find("Checked").unwrap();
        let hybrid = central_shapes(super::ViewMode::Hybrid, source, caret, pixels_per_point);
        let (preview, hybrid) = (flatten(&preview), flatten(&hybrid));
        let code_bottom = |shapes: &[&egui::Shape]| {
            shapes
                .iter()
                .find_map(|shape| match shape {
                    egui::Shape::Text(text) if text.galley.job.text.starts_with("fn main") => {
                        Some(text.visual_bounding_rect().bottom())
                    }
                    _ => None,
                })
                .expect("code text")
        };
        let header = hybrid
            .iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == source => {
                    let chars = source[..source.find("| Feature").unwrap()].chars().count();
                    Some(
                        text.pos.y
                            + text
                                .galley
                                .pos_from_cursor(egui::epaint::text::cursor::CCursor::new(chars))
                                .top(),
                    )
                }
                _ => None,
            })
            .expect("source galley");
        let rendered_table_top = preview
            .iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == "Feature" => Some(text.pos.y),
                _ => None,
            })
            .expect("preview table");
        assert!(
            (code_bottom(&hybrid) - code_bottom(&preview)).abs() < 0.01,
            "ppp {pixels_per_point}: code moved"
        );
        assert!(
            header >= code_bottom(&hybrid),
            "ppp {pixels_per_point}: table source at {header} overlaps the code ending at {}; Preview's table text is at {rendered_table_top}",
            code_bottom(&hybrid)
        );
    }
}

#[test]
fn hybrid_click_sequence_keeps_blocks_in_place() {
    use egui::epaint::text::cursor::CCursor;

    let source = "# Heading One\n\nPlain paragraph with **bold**, *italic*, `inline code` and a [link](https://example.com). 中文段落混合 English text 看看字型。\n\n## Heading Two\n\n- Bullet one\n- Bullet two with **bold**\n  - Nested bullet\n1. First\n2. Second\n- [ ] Todo item\n- [x] Done item\n\n> A block quote line\n> continues here.\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n| Feature | Status | Count |\n|---|---|---|\n| Lists | Ready | 7 |\n| A longer label | Checked | 123 |\n| 中文 and **bold** | Ready | 42 |\n\n### Heading Three\n\n---\n\nLast paragraph.\n";
    let mut app = super::tests::editor();
    app.settings.mode = super::ViewMode::Hybrid;
    app.tabs[0] = super::tab::Tab::new(super::Document::from_text(source));
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(2.975);
    crate::fonts::install_cjk_fallback(&ctx);
    crate::fonts::install_bold_family(&ctx);
    let mut run = |events: Vec<egui::Event>| {
        let mut output = central_frame(&mut app, &ctx, egui::vec2(1200.0, 700.0), events);
        let shapes = std::mem::take(&mut output.shapes);
        output.drop_without_applying_deltas();
        shapes
    };
    let text_pos = |shapes: &[egui::epaint::ClippedShape], wanted: &str| {
        shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == wanted
                    && clipped
                        .clip_rect
                        .intersect(text.visual_bounding_rect())
                        .height()
                        > 0.0 =>
            {
                Some(text.pos)
            }
            _ => None,
        })
    };
    let source_top = |shapes: &[egui::epaint::ClippedShape], needle: &str| {
        shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text == source => {
                let chars = source[..source.find(needle)?].chars().count();
                Some(text.pos.y + text.galley.pos_from_cursor(CCursor::new(chars)).top())
            }
            _ => None,
        })
    };
    let click = |pos: egui::Pos2| {
        let button = |pressed| primary(pos, pressed);
        (
            vec![egui::Event::PointerMoved(pos), button(true)],
            vec![button(false)],
        )
    };
    let mut shapes = Vec::new();
    for _ in 0..5 {
        shapes = run(Vec::new());
    }
    let start = text_pos(&shapes, "Plain paragraph with ").expect("paragraph");

    let heading = text_pos(&shapes, "Heading One").expect("heading") + egui::vec2(10.0, 10.0);
    let (down, up) = click(heading);
    run(down);
    run(up);
    for _ in 0..4 {
        shapes = run(Vec::new());
    }
    let code_before = text_pos(&shapes, "fn main() {\n    println!(\"hi\");\n}").expect("code");
    let cell = text_pos(&shapes, "Checked").expect("rendered table") + egui::vec2(5.0, 5.0);
    let table_text_before = text_pos(&shapes, "Feature").expect("rendered header").y;

    let (down, up) = click(cell);
    run(down);
    run(up);
    for _ in 0..4 {
        shapes = run(Vec::new());
    }
    let code_after =
        text_pos(&shapes, "fn main() {\n    println!(\"hi\");\n}").expect("code after");
    let header = source_top(&shapes, "| Feature").expect("table source");
    assert!(
        (code_after.y - code_before.y).abs() < 0.5,
        "code moved {} -> {} (paragraph started at {start:?})",
        code_before.y,
        code_after.y
    );
    assert!(
        header > code_after.y + 40.0 && (header - table_text_before).abs() < 20.0,
        "table source at {header}, code at {}, rendered header was at {table_text_before}",
        code_after.y
    );
}

#[test]
fn hybrid_settles_without_continuous_repaints() {
    let source = "# Title\n\nSome text with 中文.\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- item\n\nEnd.\n";
    for pixels_per_point in [1.0, 1.75, 2.975] {
        let (ctx, mut app) = hybrid_app(source, 2);
        ctx.set_pixels_per_point(pixels_per_point);
        crate::fonts::install_cjk_fallback(&ctx);
        let mut immediate = Vec::new();
        for frame in 0..12 {
            let output = central_frame(&mut app, &ctx, egui::vec2(1000.0, 700.0), vec![]);
            let delay = output
                .viewport_output
                .values()
                .map(|viewport| viewport.repaint_delay)
                .min()
                .unwrap_or(std::time::Duration::MAX);
            immediate.push(delay.is_zero());
            output.drop_without_applying_deltas();
            if frame >= 8 {
                assert!(
                    !delay.is_zero(),
                    "ppp {pixels_per_point}: frame {frame} still repaints at once: {immediate:?}"
                );
            }
        }
    }
}

fn press(pos: egui::Pos2, modifiers: egui::Modifiers) -> Vec<Vec<egui::Event>> {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    vec![
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(pos),
            button(true),
        ],
        vec![
            button(false),
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
        ],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ]
}

fn rendered_label(
    shapes: &[egui::epaint::ClippedShape],
    wanted: &str,
) -> Option<(egui::Pos2, std::sync::Arc<egui::Galley>)> {
    shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Text(text)
            if text.galley.job.text == wanted
                && clipped
                    .clip_rect
                    .intersect(text.visual_bounding_rect())
                    .height()
                    > 0.0 =>
        {
            Some((text.pos, text.galley.clone()))
        }
        _ => None,
    })
}

#[test]
fn hybrid_survives_middle_click_paste() {
    let source = "alpha\n\nbeta\n\nLAST\n";
    let (ctx, mut app) = hybrid_app(source, 1);
    app.tabs[0].focus_editor = true;
    hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new()]);
    let (pos, _) = rendered_label(&shapes, "beta").expect("rendered beta");
    let paste = egui::Event::MiddleClickPaste {
        pos: pos + egui::vec2(2.0, -12.0),
        text: "漢".to_owned(),
    };
    hybrid_frames(
        &ctx,
        &mut app,
        vec![
            vec![egui::Event::PointerMoved(pos), paste],
            Vec::new(),
            Vec::new(),
        ],
    );
}

#[test]
fn hybrid_click_maps_heading_characters_exactly() {
    let source = "# abcdefghijklmnop\n\nACTIVE\n";
    let caret = source.find("ACTIVE").unwrap();
    let mut hits = Vec::new();
    for dy in [0.25, 0.75] {
        let (ctx, mut app) = hybrid_app(source, caret);
        let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
        let (pos, galley) = rendered_label(&shapes, "abcdefghijklmnop").expect("heading");
        let target = galley.pos_from_cursor(egui::epaint::text::cursor::CCursor::new(8));
        let click = pos + egui::vec2(target.left() + 1.0, target.top() + target.height() * dy);
        hybrid_frames(&ctx, &mut app, press(click, egui::Modifiers::NONE));
        hits.push(app.tabs[0].cursor);
    }
    assert_eq!(hits, vec![10, 10]);
}

#[test]
fn hybrid_shift_click_extends_selection_to_rendered_text() {
    let source = "line one\nline two\nline three\n\nLAST\n";
    let anchor = source.find("LAST").unwrap() + 2;
    let (ctx, mut app) = hybrid_app(source, anchor);
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
    let (pos, galley) = rendered_label(&shapes, "line three").expect("rendered line three");
    let target = galley.pos_from_cursor(egui::epaint::text::cursor::CCursor::new(5));
    let click = pos + target.center().to_vec2();
    hybrid_frames(&ctx, &mut app, press(click, egui::Modifiers::SHIFT));
    let state = egui::text_edit::TextEditState::load(&ctx, app.tabs[0].editor_id).unwrap();
    let range = state.cursor.char_range().unwrap();
    let three = source.find("line three").unwrap();
    assert_eq!(range.secondary.index.0, anchor, "anchor kept");
    assert!(
        (three..three + "line three".len()).contains(&range.primary.index.0),
        "selection end {} not in `line three` ({three}..)",
        range.primary.index.0
    );
}

#[test]
fn hybrid_command_click_opens_rendered_links() {
    let source = "See [CLICKME](https://example.com) here.\n\nLAST\n";
    let caret = source.find("LAST").unwrap();
    let (ctx, mut app) = hybrid_app(source, caret);
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
    let link = shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text == "CLICKME" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("rendered link");
    let mut opened = Vec::new();
    for events in press(link, egui::Modifiers::COMMAND) {
        let mut output = central_frame(&mut app, &ctx, egui::vec2(1000.0, 500.0), events);
        opened.append(&mut output.platform_output.commands);
        output.drop_without_applying_deltas();
    }
    assert!(
        opened.iter().any(|command| matches!(command, egui::OutputCommand::OpenUrl(url) if url.url == "https://example.com")),
        "{opened:?}"
    );
    assert_eq!(app.tabs[0].cursor, caret, "caret unchanged");
}

#[test]
fn hybrid_held_click_on_table_keeps_the_clicked_cell() {
    let source = "Intro.\n\n| Feature | Status |\n|---|---|\n| Lists | Ready |\n| Longer label | Checked |\n| 中文 and **bold** | Ready |\n\nAfter.\n";
    let (ctx, mut app) = hybrid_app(source, 2);
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
    let (pos, galley) = rendered_label(&shapes, "Checked").expect("rendered cell");
    let click = pos + galley.rect.center().to_vec2();
    let button = |pressed| primary(click, pressed);
    let mut batches = vec![vec![egui::Event::PointerMoved(click), button(true)]];
    batches.extend(std::iter::repeat_n(Vec::new(), 6));
    batches.push(vec![button(false)]);
    batches.extend(std::iter::repeat_n(Vec::new(), 3));
    hybrid_frames(&ctx, &mut app, batches);
    let state = egui::text_edit::TextEditState::load(&ctx, app.tabs[0].editor_id).unwrap();
    let range = state.cursor.char_range().unwrap();
    let checked = source[..source.find("Checked").unwrap()].chars().count();
    assert_eq!(range.primary, range.secondary, "a click selects nothing");
    assert!(
        (checked..=checked + "Checked".len()).contains(&range.primary.index.0),
        "caret {} not in `Checked` ({checked}..)",
        range.primary.index.0
    );
}

pub(super) fn click_rendered_char(
    source: &str,
    caret: usize,
    shown: &str,
    nth: usize,
    modifiers: egui::Modifiers,
) -> (usize, Vec<egui::OutputCommand>) {
    use egui::epaint::text::cursor::CCursor;

    let (ctx, mut app) = hybrid_app(source, caret);
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
    let (pos, galley) =
        rendered_label(&shapes, shown).unwrap_or_else(|| panic!("rendered {shown:?}"));
    let at = galley.pos_from_cursor(CCursor::new(nth));
    let click = pos + egui::vec2(at.left() + 0.5, at.center().y);
    let mut commands = Vec::new();
    for events in press(click, modifiers) {
        let mut output = central_frame(&mut app, &ctx, egui::vec2(1000.0, 500.0), events);
        commands.append(&mut output.platform_output.commands);
        output.drop_without_applying_deltas();
    }
    (app.tabs[0].cursor, commands)
}

#[test]
fn hybrid_code_clicks_handle_tabs_and_wrapping() {
    let tabbed = "Intro.\n\n```rust\n\tlet alpha = 1;\nlet beta = 2;\n```\n\nLAST\n";
    let shown = "\tlet alpha = 1;\nlet beta = 2;";
    let (caret, _) = click_rendered_char(
        tabbed,
        tabbed.find("LAST").unwrap(),
        shown,
        1,
        egui::Modifiers::NONE,
    );
    assert_eq!(
        caret,
        tabbed.find("\tlet").unwrap() + 1,
        "just after the tab"
    );

    let long = format!("let first = \"{}\";", "x".repeat(180));
    let wrapped = format!("Intro.\n\n```rust\n{long}\nlet second = 2;\n```\n\nLAST\n");
    let shown = format!("{long}\nlet second = 2;");
    let (caret, _) = click_rendered_char(
        &wrapped,
        wrapped.find("LAST").unwrap(),
        &shown,
        110,
        egui::Modifiers::NONE,
    );
    assert_eq!(
        caret,
        wrapped.find("let first").unwrap() + 110,
        "on the wrapped row"
    );
}

#[test]
fn hybrid_click_on_link_label_edits_inside_it() {
    let source = "prefix [CLICKME](https://example.com) suffix.\n\nLAST\n";
    let (caret, commands) = click_rendered_char(
        source,
        source.find("LAST").unwrap(),
        "CLICKME",
        3,
        egui::Modifiers::NONE,
    );
    assert_eq!(caret, source.find("CLICKME").unwrap() + 3);
    assert!(
        commands.is_empty(),
        "a plain click does not open the link: {commands:?}"
    );
}

#[test]
fn hybrid_command_click_beside_a_wrapped_link_does_not_open_it() {
    let source = format!(
        "PLAIN BEFORE [{}](https://example.com) suffix.\n\nLAST\n",
        "LINK ".repeat(50).trim_end()
    );
    let caret = source.find("LAST").unwrap();
    let shown = "PLAIN BEFORE ";
    let (_, commands) = click_rendered_char(&source, caret, shown, 3, egui::Modifiers::COMMAND);
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_))),
        "{commands:?}"
    );
}

#[test]
fn hybrid_drag_from_edited_block_into_rendered_text() {
    use egui::epaint::text::cursor::CCursor;

    let source = "ACTIVE start here.\n\nTarget paragraph text.\n\nLAST\n";
    let (ctx, mut app) = hybrid_app(source, 2);
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 4]);
    let start = shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text == source => Some(
                text.pos
                    + text
                        .galley
                        .pos_from_cursor(CCursor::new(2))
                        .center()
                        .to_vec2(),
            ),
            _ => None,
        })
        .expect("source galley");
    let (pos, galley) = rendered_label(&shapes, "Target paragraph text.").expect("rendered target");
    let target = pos
        + galley
            .pos_from_cursor(CCursor::new(7))
            .left_center()
            .to_vec2()
        + egui::vec2(0.5, 0.0);
    let button = primary;
    let mut batches = vec![vec![egui::Event::PointerMoved(start), button(start, true)]];
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        batches.push(vec![egui::Event::PointerMoved(
            start + (target - start) * t,
        )]);
    }
    hybrid_frames(&ctx, &mut app, batches);
    let state = egui::text_edit::TextEditState::load(&ctx, app.tabs[0].editor_id).unwrap();
    let range = state.cursor.char_range().unwrap();
    let expected = source.find("Target").unwrap() + 7;
    assert_eq!(range.secondary.index.0, 2, "anchor");
    assert!(
        range.primary.index.0.abs_diff(expected) <= 1,
        "selection end {} expected about {expected}",
        range.primary.index.0
    );
}

#[test]
fn hybrid_edited_table_keeps_its_rendering_below_the_row_source() {
    use egui::epaint::text::cursor::CCursor;

    let source = "Intro paragraph.\n\n| Feature | Status | Notes |\n|---|---|---|\n| Lists | Ready | short |\n| Tables | Checked | a much longer note that would wrap if it were laid out as aligned source text in the editor column |\n\nAfter.\n";
    for (caret_row, pixels_per_point) in [("Lists", 1.0), ("Tables", 1.75), ("| Feature", 1.0)] {
        let caret = source.find(caret_row).unwrap() + 2;
        let preview = central_shapes(super::ViewMode::Preview, source, 0, pixels_per_point);
        let hybrid = central_shapes(super::ViewMode::Hybrid, source, caret, pixels_per_point);
        let (preview, hybrid) = (flatten(&preview), flatten(&hybrid));
        let text_y = |shapes: &[&egui::Shape], wanted: &str| {
            shapes.iter().find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == wanted => Some(text.pos.y),
                _ => None,
            })
        };
        let header = text_y(&preview, "Feature").expect("preview header");
        let shift = text_y(&hybrid, "Feature").expect("rendered header in Hybrid") - header;
        let device = shift * pixels_per_point;
        assert!(
            (device - device.round()).abs() < 0.01,
            "{caret_row}: shift {shift}"
        );
        let table = |shapes: &[&egui::Shape], shift: f32| -> Vec<String> {
            shapes
                .iter()
                .map(|shape| {
                    let mut shape = (*shape).clone();
                    shape.translate(egui::vec2(0.0, -shift));
                    shape
                })
                .filter(|shape| {
                    let rect = shape.visual_bounding_rect();
                    rect.top() > header - 20.0 && rect.bottom() < header + 120.0 && rect.left() > 20.0
                })
                .filter(|shape| !matches!(shape, egui::Shape::Text(text) if text.galley.job.text == source))
                .filter_map(|shape| shape_key(&shape))
                .collect()
        };
        let (expected, actual) = (table(&preview, 0.0), table(&hybrid, shift));
        assert!(expected.len() > 10, "only {} table shapes", expected.len());
        let (missing, extra) = shape_differences(&expected, &actual);
        assert!(
            missing.is_empty() && extra.is_empty(),
            "{caret_row} at {pixels_per_point}: table differs\nmissing:\n{}\nextra:\n{}",
            missing.join("\n"),
            extra.join("\n")
        );
        let galley = hybrid
            .iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == source => Some(text.clone()),
                _ => None,
            })
            .expect("source galley");
        let line = source.find(caret_row).unwrap();
        let chars = source[..line].chars().count();
        let row = galley.galley.pos_from_cursor(CCursor::new(chars + 2));
        let format = galley
            .galley
            .job
            .format_at_byte(egui::epaint::text::ByteIndex(line + 2));
        assert_ne!(
            format.color,
            egui::Color32::TRANSPARENT,
            "{caret_row}: source shown"
        );
        let row_bottom = galley.pos.y + row.bottom();
        assert!(
            row_bottom <= header + shift && header + shift - row_bottom < 40.0,
            "{caret_row}: source row ends at {row_bottom}, table text at {}",
            header + shift
        );
    }
}

#[test]
fn hybrid_click_after_wrapped_span_edits_the_following_text() {
    let words = "word ".repeat(70);
    for source in [
        format!("prefix **{}** SUFFIX\n\nLAST\n", words.trim_end()),
        format!("prefix [{words}](https://example.com) SUFFIX\n\nLAST\n"),
    ] {
        let caret = source.find("LAST").unwrap();
        let (clicked, _) = click_rendered_char(&source, caret, " SUFFIX", 4, egui::Modifiers::NONE);
        assert_eq!(clicked, source.find("SUFFIX").unwrap() + 3, "{source}");
    }
}

fn long_table() -> String {
    let mut source = "| Head | Status |\n|---|---|\n".to_owned();
    for i in 0..40 {
        let _ = writeln!(source, "| row{i:02} | ready |");
    }
    source.push_str("\nAFTER\n");
    source
}

fn galley_and_caret(
    shapes: &[egui::epaint::ClippedShape],
    source: &str,
    caret: usize,
) -> Option<(f32, egui::Rect, egui::Rect)> {
    use egui::epaint::text::cursor::CCursor;

    shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Text(text) if text.galley.job.text == source => Some((
            text.galley.rect.height(),
            text.galley
                .pos_from_cursor(CCursor::new(caret))
                .translate(text.pos.to_vec2()),
            clipped.clip_rect,
        )),
        _ => None,
    })
}

#[test]
fn hybrid_editing_last_table_row_keeps_the_table_scrollable() {
    let source = long_table();
    for (caret, wanted) in [
        (source.find("row39").unwrap() + 2, "last row"),
        (source.find("Head").unwrap() + 1, "header"),
    ] {
        let (ctx, mut app) = hybrid_app(&source, caret);
        let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
        let (height, _, _) = galley_and_caret(&shapes, &source, caret).expect("source galley");
        assert!(
            height > 1000.0,
            "{wanted}: source galley only {height} high"
        );
        let pos = egui::pos2(500.0, 300.0);
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -4000.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        };
        let mut batches = vec![vec![egui::Event::PointerMoved(pos), wheel]];
        batches.extend(std::iter::repeat_n(Vec::new(), 40));
        let shapes = hybrid_frames(&ctx, &mut app, batches);
        assert!(
            rendered_label(&shapes, "AFTER").is_some(),
            "{wanted}: AFTER reachable"
        );
    }
}

#[test]
fn hybrid_arrow_keys_through_a_table_keep_the_caret_visible() {
    let source = long_table();
    let (ctx, mut app) = hybrid_app(&source, source.find("Head").unwrap() + 1);
    app.tabs[0].focus_editor = true;
    hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
    let down = key(egui::Key::ArrowDown, egui::Modifiers::NONE);
    for step in 0..45 {
        let mut batches = vec![vec![down.clone()]];
        batches.extend(std::iter::repeat_n(Vec::new(), 24));
        let shapes = hybrid_frames(&ctx, &mut app, batches);
        let caret = app.tabs[0].cursor;
        let (_, rect, clip) = galley_and_caret(&shapes, &source, caret).expect("source galley");
        assert!(
            clip.top() - 0.5 <= rect.top() && rect.bottom() <= clip.bottom() + 0.5,
            "step {step}: caret {caret} row {rect:?} outside the view {clip:?}"
        );
        assert!(
            rect.height() < 60.0,
            "step {step}: caret on a collapsed row {rect:?}"
        );
    }
}

#[test]
fn hybrid_navigating_to_the_end_after_a_final_table_keeps_the_caret_visible() {
    let key = |code| key(code, egui::Modifiers::NONE);
    let mut table = "| Head | Status |\n|---|---|\n".to_owned();
    for i in 0..40 {
        let _ = writeln!(table, "| row{i:02} | ready |");
    }
    let unterminated = table.trim_end().to_owned();
    for (source, keys) in [
        (table.clone(), vec![vec![key(egui::Key::ArrowDown)]]),
        (unterminated.clone(), vec![vec![key(egui::Key::End)]]),
        (
            table.clone(),
            vec![
                vec![key(egui::Key::ArrowDown)],
                vec![key(egui::Key::Backspace)],
            ],
        ),
        (
            table.replace('\n', "\r\n"),
            vec![
                vec![key(egui::Key::ArrowDown)],
                vec![key(egui::Key::Backspace)],
            ],
        ),
        (
            unterminated,
            vec![
                vec![key(egui::Key::End)],
                vec![key(egui::Key::Enter), egui::Event::Text("\n".to_owned())],
            ],
        ),
    ] {
        let (ctx, mut app) = hybrid_app(&source, source.find("row39").unwrap() + 2);
        app.tabs[0].focus_editor = true;
        hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
        let mut shapes = Vec::new();
        for events in keys {
            let mut batches = vec![events];
            batches.extend(std::iter::repeat_n(Vec::new(), 40));
            shapes = hybrid_frames(&ctx, &mut app, batches);
        }
        let text = app.tabs[0].document.text().to_owned();
        let caret = app.tabs[0].cursor;
        let (_, rect, clip) = galley_and_caret(&shapes, &text, caret).expect("source galley");
        let row = 10.0;
        assert!(rect.height() >= row, "the end row is a real row: {rect:?}");
        let painted = egui::Rect::from_min_size(rect.min, egui::vec2(1.0, rect.height().max(row)));
        assert!(
            clip.top() - 0.5 <= painted.top() && painted.bottom() <= clip.bottom() + 0.5,
            "caret {caret} painted {painted:?} outside the view {clip:?}"
        );
    }
}

#[test]
fn hybrid_middle_click_paste_inserts_at_the_rendered_position() {
    use egui::epaint::text::cursor::CCursor;

    let paragraph = (0..80)
        .map(|i| format!("w{i:02} "))
        .collect::<Vec<_>>()
        .concat();
    let source = format!("{paragraph}\n\nLAST\n");
    for pasted in ["ZZZ".to_owned(), "line\n".repeat(40)] {
        let (ctx, mut app) = hybrid_app(&source, source.find("LAST").unwrap());
        app.tabs[0].focus_editor = true;
        let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
        let (pos, galley) = rendered_label(&shapes, paragraph.trim_end())
            .or_else(|| rendered_label(&shapes, &paragraph))
            .expect("rendered paragraph");
        let at = galley.pos_from_cursor(CCursor::new(155));
        let point = pos + egui::vec2(at.left() + 0.5, at.center().y);
        let mut batches = vec![vec![
            egui::Event::PointerMoved(point),
            egui::Event::MiddleClickPaste {
                pos: point,
                text: pasted.clone(),
            },
        ]];
        batches.extend(std::iter::repeat_n(Vec::new(), 40));
        let shapes = hybrid_frames(&ctx, &mut app, batches);
        let text = app.tabs[0].document.text().to_owned();
        assert_eq!(text.find(&pasted), Some(155), "{text}");
        let caret = app.tabs[0].cursor;
        assert_eq!(caret, 155 + pasted.chars().count());
        let (_, rect, clip) = galley_and_caret(&shapes, &text, caret).expect("source galley");
        assert!(
            clip.top() - 0.5 <= rect.top() && rect.bottom() <= clip.bottom() + 0.5,
            "caret {rect:?} outside the view {clip:?}"
        );
    }
}

#[test]
fn hybrid_dragging_a_rendered_table_scrollbar_scrolls_the_table() {
    let header: Vec<String> = (0..16).map(|i| format!("column_{i:02}_long")).collect();
    let source = format!(
        "| {} |\n|{}\n| {} |\n\nLAST\n",
        header.join(" | "),
        "---|".repeat(16),
        vec!["body"; 16].join(" | ")
    );
    let caret = source.find("LAST").unwrap();
    let (ctx, mut app) = hybrid_app(&source, caret);
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
    let before = rendered_label(&shapes, "column_00_long")
        .expect("first header")
        .0;
    let thumb = shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect)
                if rect.rect.height() <= 4.0
                    && rect.rect.width() > 30.0
                    && rect.rect.top() > before.y =>
            {
                Some(rect.rect)
            }
            _ => None,
        })
        .min_by(|a, b| a.width().total_cmp(&b.width()))
        .expect("drawn scrollbar thumb");
    assert!(
        app.tabs[0]
            .hybrid_bars
            .iter()
            .any(|bar| bar.rect.contains(thumb.center())),
        "recorded bars {:?} miss the drawn thumb {thumb:?}",
        app.tabs[0].hybrid_bars
    );
    let start = thumb.center();
    let end = start + egui::vec2(200.0, 0.0);
    let button = primary;
    let mut batches = vec![
        vec![egui::Event::PointerMoved(start)],
        vec![button(start, true)],
    ];
    for step in 1..=5 {
        batches.push(vec![egui::Event::PointerMoved(
            start + (end - start) * (step as f32 / 5.0),
        )]);
    }
    batches.push(vec![button(end, false)]);
    batches.extend(std::iter::repeat_n(Vec::new(), 3));
    let shapes = hybrid_frames(&ctx, &mut app, batches);
    let after = shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Text(text) if text.galley.job.text == "column_00_long" => Some(text.pos.x),
        _ => None,
    });
    assert!(
        after.is_none_or(|after| after < before.x - 100.0),
        "table did not scroll: {} -> {after:?}",
        before.x
    );
    let state = egui::text_edit::TextEditState::load(&ctx, app.tabs[0].editor_id).unwrap();
    let range = state.cursor.char_range().unwrap();
    assert_eq!(range.primary.index.0, caret, "caret untouched");
    assert_eq!(range.secondary.index.0, caret, "nothing selected");
}

#[test]
fn hybrid_clicking_an_empty_table_cell_types_inside_that_cell() {
    let source = "| HeadA | HeadB | HeadC |\n|---|---|---|\n| apple |  | carrot |\n\nACTIVE\n";
    let (ctx, mut app) = hybrid_app(source, source.find("ACTIVE").unwrap());
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
    let (header_pos, header) = rendered_label(&shapes, "HeadB").unwrap();
    let (body_pos, body) = rendered_label(&shapes, "apple").unwrap();
    let click = egui::pos2(
        header_pos.x + header.rect.center().x,
        body_pos.y + body.rect.center().y,
    );
    hybrid_frames(&ctx, &mut app, press(click, egui::Modifiers::NONE));
    hybrid_frames(&ctx, &mut app, vec![vec![egui::Event::Text("Z".into())]]);
    let result = app.tabs[0].document.text();
    let row = result.lines().nth(2).unwrap();
    let cells: Vec<_> = row.split('|').map(str::trim).collect();
    assert_eq!(cells, ["", "apple", "Z", "carrot", ""]);
}

#[test]
fn hybrid_clicking_inline_code_boundaries_types_inside_backticks() {
    use egui::epaint::text::cursor::CCursor;

    for (source, shown, nth, expected) in [
        ("`c` tail\n\nACTIVE", "c", 0, "`Xc` tail\n\nACTIVE"),
        ("`c` tail\n\nACTIVE", "c", 1, "`cX` tail\n\nACTIVE"),
        ("`` a`b ``\n\nACTIVE", "a`b", 0, "`` Xa`b ``\n\nACTIVE"),
        ("`` a`b ``\n\nACTIVE", "a`b", 3, "`` a`bX ``\n\nACTIVE"),
        ("`é文`\n\nACTIVE", "é文", 1, "`éX文`\n\nACTIVE"),
    ] {
        let (ctx, mut app) = hybrid_app(source, source.find("ACTIVE").unwrap());
        app.tabs[0].focus_editor = true;
        let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
        let (pos, galley) = rendered_label(&shapes, shown).unwrap();
        let at = galley.pos_from_cursor(CCursor::new(nth));
        let inset = if nth == shown.chars().count() {
            -0.5
        } else {
            0.5
        };
        let click = pos + egui::vec2(at.left() + inset, at.center().y);
        hybrid_frames(&ctx, &mut app, press(click, egui::Modifiers::NONE));
        hybrid_frames(&ctx, &mut app, vec![vec![egui::Event::Text("X".into())]]);
        assert_eq!(app.tabs[0].document.text(), expected, "{source:?}, {nth}");
    }
}

fn copy_icon(shapes: &[egui::epaint::ClippedShape]) -> Option<egui::Pos2> {
    shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Vec(parts)
            if matches!(parts[..], [egui::Shape::Path(_), egui::Shape::Rect(_)]) =>
        {
            Some(clipped.shape.visual_bounding_rect().center())
        }
        _ => None,
    })
}

#[test]
fn hybrid_code_copy_preserves_the_caret_and_selection() {
    for source in [
        "```rust\nalpha\nbeta\n```\n\nACTIVE",
        "ACTIVE\n\n> ```rust\n> alpha\n> beta\n> ```",
    ] {
        let caret = source.find("ACTIVE").unwrap();
        let (ctx, mut app) = hybrid_app(source, caret);
        app.tabs[0].focus_editor = true;
        let mut state = egui::text_edit::TextEditState::load(&ctx, app.tabs[0].editor_id).unwrap();
        let selection = egui::text::CCursorRange::two(
            egui::text::CCursor::new(caret + 3),
            egui::text::CCursor::new(caret),
        );
        state.cursor.set_char_range(Some(selection));
        state.store(&ctx, app.tabs[0].editor_id);
        let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
        let click = copy_icon(&shapes).expect("code copy icon");
        let mut commands = Vec::new();
        for events in press(click, egui::Modifiers::NONE) {
            let mut output = central_frame(&mut app, &ctx, egui::vec2(1000.0, 500.0), events);
            commands.append(&mut output.platform_output.commands);
            output.drop_without_applying_deltas();
            let state = egui::text_edit::TextEditState::load(&ctx, app.tabs[0].editor_id).unwrap();
            assert_eq!(state.cursor.char_range(), Some(selection));
        }
        assert!(commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == "alpha\nbeta\n")
        ), "{commands:?}");
        assert_eq!(app.tabs[0].document.text(), source);
    }
}

#[test]
fn hybrid_empty_fence_clicks_target_the_opening_line_end() {
    for (source, expected) in [
        ("```\n```\n\nACTIVE", 3),
        ("  ~~~\n  ~~~\n\nACTIVE", 5),
        ("```\r\n```\r\n\r\nACTIVE", 3),
        ("ACTIVE\n\n  ```\n  ```", 13),
    ] {
        let (ctx, mut app) = hybrid_app(source, source.find("ACTIVE").unwrap());
        app.tabs[0].focus_editor = true;
        let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
        let frame = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.width() > 500.0
                        && rect.rect.height() > 10.0
                        && rect.rect.height() < 80.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .expect("empty code frame");
        let click = frame.left_center() + egui::vec2(20.0, 0.0);
        hybrid_frames(&ctx, &mut app, press(click, egui::Modifiers::NONE));
        assert_eq!(app.tabs[0].cursor, expected, "{source:?}");
        hybrid_frames(&ctx, &mut app, vec![vec![egui::Event::Text("X".into())]]);
        let mut edited = source.to_owned();
        edited.insert(expected, 'X');
        assert_eq!(app.tabs[0].document.text(), edited);
    }
}

#[test]
fn hybrid_typing_after_a_code_bleed_click_edits_the_code() {
    let source = "```\nalpha\nbeta\n```\n\nACTIVE";
    let (ctx, mut app) = hybrid_app(source, source.find("ACTIVE").unwrap());
    app.tabs[0].focus_editor = true;
    let shapes = hybrid_frames(&ctx, &mut app, vec![Vec::new(); 5]);
    let (pos, galley) = rendered_label(&shapes, "alpha\nbeta").unwrap();
    let click = pos + egui::vec2(-8.0, galley.rows[0].rect().center().y);
    assert!(shapes.iter().any(|clipped| match &clipped.shape {
        egui::Shape::Rect(rect) =>
            rect.rect.width() > 500.0 && rect.rect.height() < 100.0 && rect.rect.contains(click),
        _ => false,
    }));
    hybrid_frames(&ctx, &mut app, press(click, egui::Modifiers::NONE));
    hybrid_frames(&ctx, &mut app, vec![vec![egui::Event::Text("Z".into())]]);
    assert_eq!(
        app.tabs[0].document.text(),
        "```\nZalpha\nbeta\n```\n\nACTIVE"
    );
}

#[test]
fn hybrid_tables_accept_multibyte_text_at_their_edges() {
    use egui::text::{CCursor, CCursorRange};

    let open = "| h |\n|---|\n| 中";
    let (ctx, mut app) = hybrid_app(open, open.find("| 中").unwrap());
    app.tabs[0].focus_editor = true;
    hybrid_frames(&ctx, &mut app, vec![Vec::new(); 3]);
    assert_eq!(app.tabs[0].document.text(), open);

    let closed = "| h |\n|---|\n| 中 |\n\nAfter.\n";
    let (ctx, mut app) = hybrid_app(closed, 0);
    app.tabs[0].focus_editor = true;
    let start = closed[..closed.find('中').unwrap()].chars().count();
    let mut state = egui::text_edit::TextEditState::default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(start),
        CCursor::new(start + 1),
    )));
    state.store(&ctx, app.tabs[0].editor_id);
    hybrid_frames(&ctx, &mut app, vec![Vec::new(); 3]);
    assert_eq!(app.tabs[0].document.text(), closed);
}

#[test]
fn preview_link_labels_keep_their_soft_breaks() {
    for source in [
        "[hello\nworld](https://example.com)",
        "[hello\r\nworld](https://example.com)",
    ] {
        let shapes = render(source);
        let labels: Vec<_> = flatten(&shapes)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        assert!(
            labels.iter().any(|label| label == "hello world"),
            "{labels:?}"
        );
    }
}

#[test]
fn inline_code_background_is_one_box_across_scripts() {
    let ctx = egui::Context::default();
    super::tests::editor().settings.theme.apply(&ctx);
    let fill = ctx.global_style().visuals.code_bg_color;
    for mode in [super::ViewMode::Preview, super::ViewMode::Hybrid] {
        let shapes = central_shapes(mode, "plain `code 碼` text\n", 0, 1.0);
        let boxes: Vec<_> = flatten(&shapes)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::Rect(rect) if rect.fill == fill => Some(rect.rect),
                _ => None,
            })
            .collect();
        assert_eq!(boxes.len(), 1, "{mode:?}: {boxes:?}");
    }
}
