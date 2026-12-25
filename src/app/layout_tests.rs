use egui::epaint::text::cursor::CCursor;

use super::markdown_tests::{central_shapes, flatten};
use super::ViewMode;

const LINE: f32 = 24.0;

fn place(shapes: &[egui::Shape], source: &str, word: &str) -> egui::Pos2 {
    flatten(shapes)
        .into_iter()
        .find_map(|shape| match shape {
            egui::Shape::Text(text) if text.galley.job.text != source => {
                let at = text.galley.job.text.find(word)?;
                let chars = text.galley.job.text[..at].chars().count();
                let rect = text.galley.pos_from_cursor(CCursor::new(chars));
                Some(text.pos + egui::vec2(rect.left(), rect.center().y))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{word:?} is not drawn"))
}

fn pen(shapes: &[egui::Shape], source: &str, word: &str, edited: bool) -> egui::Pos2 {
    flatten(shapes)
        .into_iter()
        .find_map(|shape| match shape {
            egui::Shape::Text(text) if (text.galley.job.text == source) == edited => {
                let at = text.galley.job.text.find(word)?;
                let chars = text.galley.job.text[..at].chars().count();
                let cursor = text.galley.layout_from_cursor(CCursor::new(chars));
                let row = &text.galley.rows[cursor.row];
                Some(text.pos + row.pos.to_vec2() + row.glyphs[cursor.column.0].pos.to_vec2())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{word:?} is not drawn"))
}

fn preview(source: &str) -> Vec<egui::Shape> {
    central_shapes(ViewMode::Preview, source, 0, 1.0)
}

fn hybrid(source: &str, caret: &str) -> Vec<egui::Shape> {
    let at = source.find(caret).expect("caret text");
    let caret = source[..at].chars().count();
    central_shapes(ViewMode::Hybrid, source, caret, 1.0)
}

fn bars(shapes: &[egui::Shape]) -> Vec<egui::Rect> {
    let mut bars: Vec<_> = flatten(shapes)
        .into_iter()
        .filter_map(|shape| match shape {
            egui::Shape::Rect(rect)
                if (rect.rect.width() - 3.0).abs() < 0.1 && rect.rect.height() > 10.0 =>
            {
                Some(rect.rect)
            }
            egui::Shape::LineSegment { points, stroke }
                if (points[0].x - points[1].x).abs() < 0.1 && stroke.width > 2.0 =>
            {
                Some(egui::Rect::from_two_pos(points[0], points[1]).expand2(egui::vec2(1.5, 0.0)))
            }
            _ => None,
        })
        .collect();
    bars.sort_by(|a, b| a.left().total_cmp(&b.left()));
    bars
}

#[test]
fn preview_separates_the_paragraphs_of_a_list_item() {
    let source = "- one\n\n- two\n\n  second\n\n- three\n  - nested\n\n  tail\n\n- four\n\nafter\n";
    let shapes = preview(source);
    let at = |word| place(&shapes, source, word);
    for (upper, lower) in [
        ("one", "two"),
        ("two", "second"),
        ("second", "three"),
        ("nested", "tail"),
        ("tail", "four"),
        ("four", "after"),
    ] {
        let gap = at(lower).y - at(upper).y;
        assert!((gap - 2.0 * LINE).abs() <= 1.0, "{upper} -> {lower}: {gap}");
    }
    assert!((at("nested").y - at("three").y - LINE).abs() <= 1.0);
    for word in ["two", "second", "three", "tail", "four"] {
        assert!((at(word).x - at("one").x).abs() <= 0.6, "{word}");
    }
}

#[test]
fn preview_tight_lists_stay_tight() {
    let source = "- one\n- two\n  - nested\n- three\n\nafter\n";
    let shapes = preview(source);
    let at = |word| place(&shapes, source, word).y;
    for (upper, lower) in [("one", "two"), ("two", "nested"), ("nested", "three")] {
        let gap = at(lower) - at(upper);
        assert!((gap - LINE).abs() <= 1.0, "{upper} -> {lower}: {gap}");
    }
}

#[test]
fn preview_tasks_line_up_with_bullets() {
    let source = "- bullet\n- [ ] open\n- [x] done\n  - plain\n  - [ ] deep\n";
    let shapes = preview(source);
    let x = |word| place(&shapes, source, word).x;
    assert!((x("open") - x("bullet")).abs() <= 0.6);
    assert!((x("done") - x("bullet")).abs() <= 0.6);
    assert!((x("deep") - x("plain")).abs() <= 0.6);
}

#[test]
fn preview_tables_honour_column_alignment() {
    let source = "| Name | Right | Centre |\n|---|---:|:---:|\n| a wide first cell | 1 | c |\n| x | 22222222 | a wide centred cell |\n";
    let shapes = preview(source);
    let span = |word: &str| {
        flatten(&shapes)
            .into_iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == word => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{word}"))
    };
    let wide = span("22222222");
    for word in ["Right", "1"] {
        assert!((span(word).right() - wide.right()).abs() <= 1.0, "{word}");
    }
    let wide = span("a wide centred cell");
    for word in ["Centre", "c"] {
        let off = span(word).center().x - wide.center().x;
        assert!(off.abs() <= 1.0, "{word}: {off}");
    }
    assert!((span("Name").left() - span("x").left()).abs() <= 1.0);
}

#[test]
fn preview_table_rows_have_equal_height() {
    let source = "before\n\n| A | B |\n|---|---|\n| one | 1 |\n| two | 2 |\n\nafter\n";
    let shapes = preview(source);
    let frame = flatten(&shapes)
        .into_iter()
        .find_map(|shape| match shape {
            egui::Shape::Rect(rect) if rect.stroke.width > 0.0 && rect.rect.width() < 300.0 => {
                Some(rect.rect)
            }
            _ => None,
        })
        .expect("table frame");
    let centre = |word| place(&shapes, source, word).y;
    let above = centre("A") - frame.top();
    let below = frame.bottom() - centre("two");
    let pitch = centre("two") - centre("one");
    assert!((above - below).abs() <= 1.5, "above {above}, below {below}");
    assert!((above * 2.0 - pitch).abs() <= 2.5, "{above} / {pitch}");
    assert!((centre("one") - centre("A") - pitch).abs() <= 1.0);
}

#[test]
fn preview_rule_sits_midway_between_its_neighbours() {
    let source = "above\n\n---\n\nbelow\n";
    let shapes = preview(source);
    let rule = flatten(&shapes)
        .into_iter()
        .find_map(|shape| match shape {
            egui::Shape::LineSegment { points, .. }
                if (points[0].y - points[1].y).abs() < 0.1 && points[1].x - points[0].x > 300.0 =>
            {
                Some(points[0].y)
            }
            _ => None,
        })
        .expect("rule");
    let above = rule - place(&shapes, source, "above").y;
    let below = place(&shapes, source, "below").y - rule;
    assert!((above - below).abs() <= 1.5, "above {above}, below {below}");
}

#[test]
fn code_blocks_draw_their_copy_icon_without_a_font_glyph() {
    for mode in [ViewMode::Preview, ViewMode::Hybrid] {
        let shapes = central_shapes(mode, "intro\n\n```\ncode\n```\n", 0, 1.0);
        assert!(
            !flatten(&shapes).iter().any(
                |shape| matches!(shape, egui::Shape::Text(text) if text.galley.job.text == "🗐")
            ),
            "{mode:?}: no Windows font egui falls back to has this glyph"
        );
    }
}

#[test]
fn hybrid_edited_blocks_keep_preview_positions() {
    for (source, caret, words) in [
        (
            "intro\n\n- one\n- two\n  - nested\n    - third\n- three\n\nafter\n",
            "one",
            &["one", "two", "nested", "third", "three"][..],
        ),
        (
            "intro\n\n- one\n\n- two\n\n  second\n\n- three\n\nafter\n",
            "two",
            &["one", "two", "second", "three"],
        ),
        (
            "intro\n\n1. one\n2. two\n   1. nested\n10. ten\n\nafter\n",
            "two",
            &["one", "two", "nested", "ten"],
        ),
        (
            "intro\n\n- [x] done\n- [ ] open\n  - [ ] deep\n- plain\n\nafter\n",
            "open",
            &["done", "deep", "plain"],
        ),
        (
            "intro\n\n> one\n>\n> two\n>\n> > inner\n>\n> tail\n\nafter\n",
            "two",
            &["one", "two", "inner", "tail"],
        ),
        (
            "intro\n\n> quoted\n>\n> - one\n> - two\n>   - nested\n>\n> tail\n\nafter\n",
            "one",
            &["quoted", "one", "two", "nested", "tail"],
        ),
        (
            "intro\n\n- item\n\n  ```rust\n  let x = 1;\n  ```\n\n- next\n\nafter\n",
            "item",
            &["item", "let", "next"],
        ),
        ("intro\n\n---\n\nafter\n", "---", &[]),
    ] {
        let rendered = preview(source);
        let edited = hybrid(source, caret);
        for word in words {
            let want = pen(&rendered, source, word, false);
            let got = pen(&edited, source, word, true);
            assert!(
                (want.x - got.x).abs() <= 1.0 && (want.y - got.y).abs() <= 1.0,
                "{word:?} in {source:?}: Preview {want:?}, Hybrid {got:?}"
            );
        }
        let want = place(&rendered, source, "after");
        let got = place(&edited, source, "after");
        assert!(
            (want.y - got.y).abs() <= 1.0,
            "after {source:?}: Preview {want:?}, Hybrid {got:?}"
        );
    }
}

#[test]
fn hybrid_wrapped_lines_continue_under_their_text() {
    let long = "word ".repeat(60);
    for (source, caret) in [
        (format!("intro\n\n- {long}\n- next\n\nafter\n"), "next"),
        (format!("intro\n\n- {long}\n- next\n\nafter\n"), "word"),
        (format!("intro\n\n> {long}\n>\n> next\n\nafter\n"), "next"),
        (format!("intro\n\n1. a\n   - {long}\n\nafter\n"), "a\n"),
    ] {
        let shapes = hybrid(&source, caret);
        let galley = flatten(&shapes)
            .into_iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text == source => Some(&text.galley),
                _ => None,
            })
            .expect("source galley");
        let start = source[..source.find("word").unwrap()].chars().count();
        let left = galley.pos_from_cursor(CCursor::new(start)).left();
        let mut rows = 0;
        let mut chars = 0;
        for row in &galley.rows {
            let count = row.char_count_including_newline().0;
            if chars > start && chars < start + long.trim_end().len() {
                rows += 1;
                let first = row.pos.x + row.row.glyphs.first().map_or(0.0, |g| g.pos.x);
                assert!((first - left).abs() <= 1.0, "{first} vs {left}");
                assert!(row.rect().right() <= galley.job.wrap.max_width + 1.0);
            }
            chars += count;
        }
        assert!(rows >= 1, "the fixture must wrap");
        assert_eq!(chars, source.chars().count());
        let rendered = preview(&source);
        let want = place(&rendered, &source, "after").y;
        let got = place(&shapes, &source, "after").y;
        assert!((want - got).abs() <= 1.0, "Preview {want}, Hybrid {got}");
    }
}

#[test]
fn hybrid_edited_quotes_keep_their_bars() {
    let source = "intro\n\n> one\n>\n> two\n>\n> > inner\n>\n> tail\n\nafter\n";
    let rendered = bars(&preview(source));
    assert_eq!(rendered.len(), 2, "{rendered:?}");
    let edited = bars(&hybrid(source, "two"));
    assert_eq!(edited.len(), 2, "{edited:?}");
    for (want, got) in rendered.iter().zip(&edited) {
        assert!((want.left() - got.left()).abs() <= 1.0, "{want:?} {got:?}");
        assert!((want.top() - got.top()).abs() <= 1.5, "{want:?} {got:?}");
        assert!(
            (want.bottom() - got.bottom()).abs() <= 1.5,
            "{want:?} {got:?}"
        );
    }
}

fn sized(
    mode: ViewMode,
    source: &str,
    caret: usize,
    font_size: f32,
    pixels_per_point: f32,
    width: f32,
) -> Vec<egui::Shape> {
    let ctx = egui::Context::default();
    crate::fonts::install_cjk_fallback(&ctx);
    crate::fonts::install_bold_family(&ctx);
    egui_extras::install_image_loaders(&ctx);
    ctx.set_pixels_per_point(pixels_per_point);
    let mut app = super::tests::editor();
    app.settings.mode = mode;
    app.settings.font_size = font_size;
    app.tabs[0].document = super::document::Document::from_text(source);
    super::markdown_tests::pin_caret(&ctx, &mut app, caret);
    let mut shapes: Vec<egui::Shape> = Vec::new();
    let pictures = source.contains("![");
    let mut frames = 0;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while frames < 6 {
        let pictured = shapes
            .iter()
            .any(|shape| shape.texture_id() != egui::TextureId::default());
        if !pictures || pictured || std::time::Instant::now() > deadline {
            frames += 1;
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1400.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            app.sync_visuals(ui.ctx());
            app.central_area(ui);
        });
        shapes = output
            .shapes
            .iter()
            .filter(|shape| {
                shape
                    .clip_rect
                    .intersect(shape.shape.visual_bounding_rect())
                    .is_positive()
            })
            .map(|shape| shape.shape.clone())
            .collect();
        output.drop_without_applying_deltas();
        if pictures {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    shapes
}

#[test]
fn hybrid_carets_do_not_move_the_blocks_around_them() {
    let sources = [
        (
            "HEAD\n\nMID\n# BETA\n\nTAIL\n",
            &["HEAD", "MID", "BETA", "TAIL"][..],
        ),
        ("HEAD\n\nMID\n\n\n\n\nTAIL\n", &["HEAD", "MID", "TAIL"]),
        ("HEAD\n\n##### MID\n\nTAIL\n", &["HEAD", "MID", "TAIL"]),
        ("HEAD\n\n###### MID\n\nTAIL\n", &["HEAD", "MID", "TAIL"]),
        (
            "HEAD\n\n> MID\n> > BETA\n\nTAIL\n",
            &["HEAD", "MID", "BETA", "TAIL"],
        ),
        (
            "HEAD\n\n> MID\n>\n> # BETA\n\nTAIL\n",
            &["HEAD", "MID", "BETA", "TAIL"],
        ),
        (
            "HEAD\n\n- MID\n  - BETA\n\n  after\n\nTAIL\n",
            &["HEAD", "MID", "BETA", "after", "TAIL"],
        ),
        (
            "HEAD\n\n3. MID\n4. BETA\n\nTAIL\n",
            &["HEAD", "MID", "BETA", "TAIL"],
        ),
        (
            "MID\n- one\n- BETA\n> quote\n\nTAIL\n",
            &["MID", "one", "BETA", "TAIL"],
        ),
        ("HEAD\n\n***\n\nTAIL\n", &["HEAD", "TAIL"]),
        (
            "HEAD\n\n- MID\n\n      BETA\n        deep\n\nTAIL\n",
            &["HEAD", "MID", "BETA", "deep", "TAIL"],
        ),
        (
            "MID\n\n- one\n\n  | A | B |\n  |---|---|\n  | BETA | NEXT |\n\nTAIL\n",
            &["MID", "one", "BETA", "NEXT", "TAIL"],
        ),
        (
            "MID[^n]\n\n[^n]: BETA\n\n    NEXT\n\nTAIL\n",
            &["MID", "BETA", "NEXT", "TAIL"],
        ),
        (
            "1. [x] MID\n2. [ ] BETA\n   - [ ] NEXT\n\nTAIL\n",
            &["MID", "BETA", "NEXT", "TAIL"],
        ),
    ];
    std::thread::scope(|scope| {
        for (font_size, pixels_per_point) in [(14.0, 1.0), (10.0, 1.0), (15.0, 1.5), (24.0, 1.0)] {
            for (source, words) in sources {
                scope.spawn(move || {
                    compare_every_caret(source, words, font_size, pixels_per_point);
                });
            }
        }
    });
}

fn compare_every_caret(source: &str, words: &[&str], font_size: f32, pixels_per_point: f32) {
    let shapes = |mode, caret| sized(mode, source, caret, font_size, pixels_per_point, 700.0);
    let rendered = shapes(ViewMode::Preview, 0);
    for caret in words {
        let edited = shapes(ViewMode::Hybrid, source.find(caret).unwrap());
        for word in words {
            let overlaid = flatten(&edited).iter().any(
                |shape| matches!(shape, egui::Shape::Text(text) if text.galley.job.text != source && text.galley.job.text.contains(word)),
            );
            let want = pen(&rendered, source, word, false);
            let got = pen(&edited, source, word, !overlaid);
            assert!(
                (want.y - got.y).abs() <= 1.0,
                "{word} with the caret on {caret} in {source:?} at {font_size}/{pixels_per_point}: Preview {want:?}, Hybrid {got:?}"
            );
        }
    }
}

#[test]
fn hybrid_editing_an_image_keeps_the_image() {
    let source = "HEAD\n\n![MID](assets/icon.png)\n\nTAIL\n";
    let rendered = sized(ViewMode::Preview, source, 0, 14.0, 1.0, 400.0);
    let want = place(&rendered, source, "TAIL").y;
    assert!(want > 300.0, "the image must be loaded: {want}");
    let beside = sized(
        ViewMode::Hybrid,
        source,
        source.find("\nTAIL").unwrap(),
        14.0,
        1.0,
        400.0,
    );
    let got = place(&beside, source, "TAIL").y;
    assert!(
        (want - got).abs() <= 1.0,
        "beside: Preview {want}, Hybrid {got}"
    );
    let inside = sized(
        ViewMode::Hybrid,
        source,
        source.find("MID").unwrap(),
        14.0,
        1.0,
        400.0,
    );
    let got = place(&inside, source, "TAIL").y;
    assert!(
        (want + LINE - got).abs() <= 1.0,
        "inside, one source row is added: Preview {want}, Hybrid {got}"
    );
}

#[test]
fn long_ordered_markers_are_not_cut_off() {
    let source = "123456789. MID\n2. BETA\n\nTAIL\n";
    for (mode, caret) in [(ViewMode::Preview, "TAIL"), (ViewMode::Hybrid, "BETA")] {
        for font_size in [14.0, 24.0] {
            let at = source.find(caret).unwrap();
            let shapes = sized(mode, source, at, font_size, 1.0, 500.0);
            let left = flatten(&shapes)
                .iter()
                .find_map(|shape| match shape {
                    egui::Shape::Text(text) if text.galley.job.text == "123456789." => {
                        Some(text.pos.x)
                    }
                    _ => None,
                })
                .expect("marker");
            assert!(left >= 0.0, "{mode:?} at {font_size}: starts at {left}");
        }
    }
}

#[test]
fn preview_links_keep_hard_breaks() {
    let source = "[one  \ntwo](https://example.org)\n\nTAIL\n";
    let shapes = preview(source);
    let at = |word| place(&shapes, source, word);
    assert!((at("two").y - at("one").y - LINE).abs() <= 1.0);
    assert!((at("TAIL").y - at("two").y - 2.0 * LINE).abs() <= 1.0);
    assert!(
        (at("one").y - LINE).abs() <= LINE,
        "starts on the first row"
    );
}

#[test]
fn preview_nested_strong_stays_strong() {
    let source = "**a __b__ MID** end\n";
    let shapes = preview(source);
    let family = |word: &str| {
        flatten(&shapes)
            .into_iter()
            .find_map(|shape| match shape {
                egui::Shape::Text(text) if text.galley.job.text.trim() == word => {
                    Some(text.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{word}"))
    };
    assert_eq!(family("MID"), family("a"));
    assert_ne!(family("MID"), family("end"));
}

#[test]
fn preview_separates_the_paragraphs_of_a_footnote() {
    let source = "MID[^a]\n\n[^a]: BETA\n\n    more\n\nTAIL\n";
    let shapes = preview(source);
    let at = |word| place(&shapes, source, word).y;
    assert!((at("more") - at("BETA") - 2.0 * LINE).abs() <= 1.0);
    assert!((at("TAIL") - at("more") - 2.0 * LINE).abs() <= 1.0);
}

#[test]
fn hybrid_edited_indented_code_keeps_its_relative_indentation() {
    let source = "HEAD\n\n    MID\n      deep\n    BETA\n\nTAIL\n";
    let rendered = preview(source);
    for caret in ["MID", "deep", "BETA"] {
        let edited = hybrid(source, caret);
        let at = |word| pen(&edited, source, word, true);
        assert!((at("MID").x - at("BETA").x).abs() <= 0.1, "{caret}");
        let step = pen(&rendered, source, "deep", false).x - pen(&rendered, source, "MID", false).x;
        let got = at("deep").x - at("MID").x;
        assert!((got - step).abs() <= 1.0, "{caret}: {got} vs {step}");
        for word in ["MID", "deep", "BETA"] {
            let want = pen(&rendered, source, word, false).y;
            assert!((want - at(word).y).abs() <= 1.0, "{word} with {caret}");
        }
    }
}

#[test]
fn hybrid_rows_stay_ordered_for_every_caret() {
    const PARTS: [&str; 16] = [
        "plain 中文 text\n",
        "> quote\n> > deep\n",
        ">\n",
        "- item\n  - nested\n\n    more\n",
        "- - twice\n",
        "- [ ] task\n- [x]\n",
        "-\n",
        "12. ten\r\n13. next\r\n",
        "\n",
        "\n\n\n",
        "    code\n\n      deep\n",
        "- ```rust\n  let x = 1;\n  ```\n",
        "> ~~~\n> open\n",
        "#\n## H\nSetext\n===\n",
        "| a | b |\n|--:|:-:|\n| 1 | 2 |\n",
        "\t- tab\n***\n[^n]: note\n<b>\n  html\n</b>",
    ];
    let palette = crate::theme::Theme::Dark.palette();
    std::thread::scope(|scope| {
        for first in PARTS {
            scope.spawn(move || {
                let ctx = egui::Context::default();
                ctx.run_ui(egui::RawInput::default(), |ui| {
                    for second in PARTS {
                        for third in ["", "tail", "\n- end\n"] {
                            let source = format!("{first}{second}{third}");
                            let count = source.chars().count();
                            for caret in 0..=count {
                                let mut outline = super::hybrid_lines::outline(ui, &source);
                                let job = super::hybrid::layout_lines(
                                    ui,
                                    &source,
                                    caret..caret,
                                    palette,
                                    120.0,
                                    &outline,
                                );
                                job.debug_sanity_check();
                                let shown = 0..source.len();
                                let reveal = super::hybrid::reveal_lines(&source, caret..caret);
                                outline.space(ui, &shown, &reveal);
                                let galley = outline.galley(ui, job, &shown);
                                let chars: usize = galley
                                    .rows
                                    .iter()
                                    .map(|row| row.char_count_including_newline().0)
                                    .sum();
                                assert_eq!(chars, count, "{source:?} at {caret}");
                                for rows in galley.rows.windows(2) {
                                    assert!(
                                        rows[1].pos.y + 0.6 >= rows[0].rect().bottom(),
                                        "{source:?} at {caret}"
                                    );
                                }
                                let bottom = galley.rows.last().unwrap().rect().bottom();
                                assert!(galley.rect.bottom() + 0.1 >= bottom, "{source:?}");
                            }
                        }
                    }
                })
                .drop_without_applying_deltas();
            });
        }
    });
}

#[test]
fn typing_does_not_redo_the_frame() {
    let source = "HEAD\n\n| left | b |\n|---|--:|\n| 1 | 2 |\n\nMID\n\n| c | d |\n|--:|---|\n| 333 | 4 |\n\nTAIL\n";
    for mode in [ViewMode::Split, ViewMode::Hybrid] {
        for word in ["HEAD", "MID", "TAIL", "left"] {
            let ctx = egui::Context::default();
            crate::fonts::install_bold_family(&ctx);
            let mut app = super::tests::editor();
            app.settings.mode = mode;
            app.tabs[0].document = super::document::Document::from_text(source);
            app.tabs[0].focus_editor = true;
            super::markdown_tests::pin_caret(&ctx, &mut app, source.find(word).unwrap());
            for frame in 0..12 {
                let events = if frame < 6 {
                    Vec::new()
                } else {
                    vec![egui::Event::Text("x".to_owned())]
                };
                let input = egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 700.0),
                    )),
                    ..Default::default()
                };
                let output = ctx.run_ui(input, |ui| {
                    app.sync_visuals(ui.ctx());
                    app.central_area(ui);
                });
                let passes = output.platform_output.num_completed_passes;
                let reasons = output.platform_output.request_discard_reasons.clone();
                output.drop_without_applying_deltas();
                assert!(
                    frame < 5 || passes == 1,
                    "{mode:?}, {word}, frame {frame}: {passes} passes, {reasons:?}"
                );
            }
            assert!(app.tabs[0].document.text().contains("xxxxxx"), "typed");
        }
    }
}

#[test]
fn hybrid_clicks_land_in_aligned_table_cells() {
    for rule in ["---", "--:", ":-:"] {
        let source = format!("intro\n\n| Wide header | b |\n|{rule}|---|\n| 12345 | c |\n\nLAST\n");
        for nth in [1, 3, 4] {
            let (caret, _) = super::markdown_tests::click_rendered_char(
                &source,
                source.find("LAST").unwrap(),
                "12345",
                nth,
                egui::Modifiers::NONE,
            );
            assert_eq!(caret, source.find("12345").unwrap() + nth, "{rule}, {nth}");
        }
    }
}

#[test]
fn hybrid_edited_images_stay_clear_of_their_neighbours() {
    let picture = "![MID](assets/icon.png)";
    for source in [
        format!("HEAD\n\n- {picture}\n- BETA\n\nTAIL\n"),
        format!("HEAD\n\n> {picture}\n>\n> BETA\n\nTAIL\n"),
        format!("HEAD\n\n{picture}\nBETA\n\nTAIL\n"),
    ] {
        let pictures = |shapes: &[egui::Shape]| -> Vec<egui::Rect> {
            flatten(shapes)
                .into_iter()
                .filter(|shape| shape.texture_id() != egui::TextureId::default())
                .map(egui::Shape::visual_bounding_rect)
                .collect()
        };
        let rendered = pictures(&sized(ViewMode::Preview, &source, 0, 14.0, 1.0, 400.0));
        for caret in ["MID", "BETA", "HEAD", "TAIL"] {
            let Some(at) = source.find(caret) else {
                continue;
            };
            let shapes = sized(ViewMode::Hybrid, &source, at, 14.0, 1.0, 400.0);
            let pictures = pictures(&shapes);
            assert_eq!(
                pictures.len(),
                rendered.len(),
                "{source:?} with the caret on {caret}"
            );
            for (want, got) in rendered.iter().zip(&pictures) {
                assert!(
                    (want.width() - got.width()).abs() <= 1.0
                        && (want.left() - got.left()).abs() <= 1.0,
                    "{source:?} with the caret on {caret}: Preview {want:?}, Hybrid {got:?}"
                );
            }
            let own = flatten(&shapes).iter().any(
                |shape| matches!(shape, egui::Shape::Text(text) if text.galley.job.text == "TAIL"),
            );
            let tail = pen(&shapes, &source, "TAIL", !own).y - LINE;
            for (index, picture) in pictures.iter().enumerate() {
                assert!(
                    picture.bottom() <= tail + 6.0,
                    "{source:?} with the caret on {caret}: {picture:?} runs into TAIL at {tail}"
                );
                assert!(
                    picture.right() <= 400.0,
                    "{source:?}: {picture:?} is cut off"
                );
                for other in &pictures[..index] {
                    assert!(
                        !other.shrink(1.0).intersects(picture.shrink(1.0)),
                        "{source:?} with the caret on {caret}: {other:?} covers {picture:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn numbered_tasks_show_both_the_number_and_the_checkbox() {
    let source = "1. [x] MID\n2. [ ] BETA\n\nTAIL\n";
    for (mode, caret) in [
        (ViewMode::Preview, "MID"),
        (ViewMode::Hybrid, "MID"),
        (ViewMode::Hybrid, "TAIL"),
    ] {
        for font_size in [14.0, 24.0] {
            let at = source.find(caret).unwrap();
            let shapes = sized(mode, source, at, font_size, 1.0, 500.0);
            let shapes = flatten(&shapes);
            let number = shapes
                .iter()
                .find_map(|shape| match shape {
                    egui::Shape::Text(text) if text.galley.job.text == "2." => {
                        Some(shape.visual_bounding_rect())
                    }
                    _ => None,
                })
                .expect("number");
            let checkbox = shapes
                .iter()
                .find_map(|shape| match shape {
                    egui::Shape::Rect(rect)
                        if (10.0..20.0).contains(&rect.rect.width())
                            && rect.rect.y_range().contains(number.center().y) =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .expect("checkbox");
            assert!(
                number.right() < checkbox.left(),
                "{mode:?} with the caret on {caret} at {font_size}: {number:?} meets {checkbox:?}"
            );
        }
    }
}

#[test]
fn hybrid_nested_boxes_match_preview() {
    let boxes = |shapes: &[egui::Shape]| -> Vec<egui::Rect> {
        flatten(shapes)
            .into_iter()
            .filter_map(|shape| match shape {
                egui::Shape::Rect(rect)
                    if rect.rect.width() > 60.0 && rect.rect.height() < 200.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect()
    };
    for (source, carets) in [
        ("HEAD\n\n- MID\n\n      BETA\n        deep\n\nTAIL\n", &["MID", "BETA"][..]),
        ("HEAD\n\n- MID\n\n  ```\n  BETA\n  ```\n\nTAIL\n", &["MID", "BETA"]),
        ("HEAD\n\n    BETA\n\nTAIL\n", &["BETA"]),
        (
            "HEAD\n\n- MID\n\n  | A | B |\n  |---|---|\n  | wide enough | 1 |\n  | c | 2 |\n\nTAIL\n",
            &["MID"],
        ),
    ] {
        let rendered = boxes(&sized(ViewMode::Preview, source, 0, 14.0, 1.0, 500.0));
        assert!(!rendered.is_empty(), "{source:?}");
        for caret in carets {
            let at = source.find(caret).unwrap();
            let edited = boxes(&sized(ViewMode::Hybrid, source, at, 14.0, 1.0, 500.0));
            for want in &rendered {
                assert!(
                    edited.iter().any(|got| {
                        (want.min - got.min).abs().max_elem() <= 1.5
                            && (want.max - got.max).abs().max_elem() <= 1.5
                    }),
                    "{source:?} with the caret on {caret}: Preview {want:?}, Hybrid {edited:?}"
                );
            }
        }
    }
}

#[test]
fn quote_bars_run_beside_their_images() {
    let source = "HEAD\n\n> ![MID](assets/icon.png)\n\nTAIL\n";
    for (mode, caret) in [
        (ViewMode::Preview, "HEAD"),
        (ViewMode::Hybrid, "HEAD"),
        (ViewMode::Hybrid, "MID"),
    ] {
        let at = source.find(caret).unwrap();
        let shapes = sized(mode, source, at, 14.0, 1.0, 400.0);
        let shapes = flatten(&shapes);
        let picture = shapes
            .iter()
            .find(|shape| shape.texture_id() != egui::TextureId::default())
            .expect("picture")
            .visual_bounding_rect();
        let bar = shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::LineSegment { points, stroke } if (stroke.width - 3.0).abs() < 0.1 => {
                    Some(points[1].y)
                }
                _ => None,
            })
            .fold(0.0, f32::max);
        assert!(
            (picture.bottom() - bar - 5.0).abs() <= 2.0,
            "{mode:?} with the caret on {caret}: the bar ends at {bar}, the picture is {picture:?}"
        );
    }
}
