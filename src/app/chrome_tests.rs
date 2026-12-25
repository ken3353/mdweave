use super::tests::{editor, key};
use super::{Lang, MdWeave, Modal};
use egui::{epaint::TextShape, vec2, Context, Event, Key, Modifiers, Pos2, Rect, Shape, Vec2};

fn draw(app: &mut MdWeave, ctx: &Context, size: Vec2, events: Vec<Event>) -> egui::FullOutput {
    let mut frame = eframe::Frame::_new_kittest();
    ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ui| eframe::App::ui(app, ui, &mut frame),
    )
}

fn frame(app: &mut MdWeave, ctx: &Context, size: Vec2, events: Vec<Event>) -> Vec<TextShape> {
    let output = draw(app, ctx, size, events);
    let mut texts = Vec::new();
    for clipped in &output.shapes {
        for shape in super::markdown_tests::flatten(std::slice::from_ref(&clipped.shape)) {
            if let Shape::Text(t) = shape {
                let rect = t.visual_bounding_rect();
                if clipped.clip_rect.contains_rect(rect) {
                    texts.push(t.clone());
                }
            }
        }
    }
    output.drop_without_applying_deltas();
    texts
}

fn settled(app: &mut MdWeave, ctx: &Context, size: Vec2) -> Vec<TextShape> {
    for _ in 0..5 {
        frame(app, ctx, size, vec![]);
    }
    frame(app, ctx, size, vec![])
}

fn label<'a>(texts: &'a [TextShape], name: &str) -> &'a TextShape {
    texts
        .iter()
        .find(|t| t.galley.job.text == name)
        .unwrap_or_else(|| panic!("missing or clipped {name}"))
}

#[test]
fn shortcuts_fit_and_dismiss_in_small_windows() {
    for size in [vec2(600.0, 400.0), vec2(240.0, 160.0)] {
        let ctx = Context::default();
        let mut app = editor();
        app.settings.lang = Some(Lang::En);
        app.modal = Modal::Shortcuts;
        let texts = settled(&mut app, &ctx, size);
        label(&texts, "Close");
        label(&texts, "Keyboard Shortcuts");
        label(&texts, "New");
        frame(
            &mut app,
            &ctx,
            size,
            vec![key(Key::Escape, Modifiers::NONE)],
        );
        assert_eq!(app.modal, Modal::None);
    }
}

#[test]
fn unsaved_actions_fit_long_names_in_every_language() {
    for &lang in Lang::ALL {
        let ctx = Context::default();
        crate::fonts::install_cjk_fallback(&ctx);
        let mut app = editor();
        app.settings.lang = Some(lang);
        let path = std::path::PathBuf::from(format!("{}.md", "longfile".repeat(15)));
        app.tabs[0].document =
            super::Document::recover("edit".into(), Some(&path), super::Encoding::Utf8);
        app.modal = Modal::UnsavedChanges;
        let texts = settled(&mut app, &ctx, vec2(240.0, 160.0));
        for key in ["dialog.save", "dialog.discard", "dialog.cancel"] {
            label(&texts, app.t(key));
        }
    }
}

#[test]
fn error_action_has_clearance() {
    let ctx = Context::default();
    let mut app = editor();
    app.modal = Modal::Error("Operation failed".into());
    let texts = settled(&mut app, &ctx, vec2(600.0, 400.0));
    let message = label(&texts, "Operation failed");
    let gap = label(&texts, "OK").pos.y - message.pos.y - message.galley.size().y;
    assert!(gap >= 8.0, "gap {gap}");
}

#[test]
fn long_active_tab_keeps_close_and_new_visible() {
    let ctx = Context::default();
    let mut app = editor();
    let size = vec2(320.0, 400.0);
    for _ in 0..5 {
        app.new_document();
    }
    let path = std::path::PathBuf::from(format!("{}.md", "wide".repeat(40)));
    app.add_document(super::Document::recover(
        "edit".into(),
        Some(&path),
        super::Encoding::Utf8,
    ));
    for _ in 0..40 {
        frame(&mut app, &ctx, size, vec![]);
    }
    let texts = settled(&mut app, &ctx, size);
    let plus = label(&texts, "+");
    let name = texts
        .iter()
        .find(|t| t.galley.job.text.starts_with("*wide"))
        .expect("active name");
    assert!(name.galley.size().x < 240.0);
    assert!(texts
        .iter()
        .any(|t| t.galley.job.text == "×" && t.pos.x > name.pos.x && t.pos.x < plus.pos.x));
}

#[test]
fn compact_status_keeps_controls_and_document_state() {
    let ctx = Context::default();
    let mut app = editor();
    app.settings.lang = Some(Lang::Fr);
    app.settings.zoom = 2.5;
    app.tabs[0].document.text_mut().push_str("first\nsecond");
    app.tabs[0]
        .document
        .set_encoding(super::Encoding::Windows1252);
    let texts = settled(&mut app, &ctx, vec2(240.0, 160.0));
    for name in ["Windows-1252", "250%", "🔗"] {
        label(&texts, name);
    }
    assert!(texts.iter().any(|t| t.galley.job.text.starts_with('●')));
}

#[test]
fn status_path_starts_at_left_margin() {
    let ctx = Context::default();
    let mut app = editor();
    app.settings.lang = Some(Lang::En);
    let texts = settled(&mut app, &ctx, vec2(1100.0, 500.0));
    let path = texts
        .iter()
        .find(|t| t.galley.job.text == "Untitled" && t.pos.y > 450.0)
        .unwrap();
    assert!(
        (path.visual_bounding_rect().left() - 8.0).abs() < 3.0,
        "{:?}",
        path.visual_bounding_rect()
    );
}

#[test]
fn status_encoding_matches_counter_size() {
    let ctx = Context::default();
    let mut app = editor();
    app.settings.lang = Some(Lang::En);
    let texts = settled(&mut app, &ctx, vec2(1100.0, 500.0));
    let font = |s| {
        label(&texts, s).galley.job.sections[0]
            .format
            .font_id
            .clone()
    };
    assert_eq!(font("UTF-8"), font("Lines: 1"));
}

#[test]
fn ruler_zero_is_visible_and_centered_on_text_origin() {
    let ctx = Context::default();
    let mut app = editor();
    app.settings.mode = super::ViewMode::Edit;
    app.tabs[0].document = super::Document::from_text("text");
    for font_size in [10.0, 14.0, 24.0] {
        app.settings.font_size = font_size;
        let texts = settled(&mut app, &ctx, vec2(600.0, 400.0));
        let zero = label(&texts, "0");
        assert!(
            (zero.pos.x + zero.galley.size().x * 0.5 - label(&texts, "text").pos.x).abs() <= 1.0
        );
    }
}

#[test]
fn text_clears_gutter_in_edit_and_split() {
    let ctx = Context::default();
    let mut app = editor();
    app.tabs[0].document = super::Document::from_text("source");
    for mode in [super::ViewMode::Edit, super::ViewMode::Split] {
        app.settings.mode = mode;
        let texts = settled(&mut app, &ctx, vec2(600.0, 400.0));
        let one = label(&texts, "1");
        let text = label(&texts, "source");
        let margin = text.pos.x - one.pos.x - one.galley.size().x;
        assert!(margin >= 12.0, "gutter and inset together {margin}");
    }
}

fn scroll(app: &mut MdWeave, ctx: &Context, x: f32, delta: f32) -> Vec<TextShape> {
    let size = vec2(1000.0, 500.0);
    let events = vec![
        Event::PointerMoved(egui::pos2(x, 180.0)),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, delta),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        },
    ];
    frame(app, ctx, size, events);
    for _ in 0..24 {
        frame(app, ctx, size, vec![]);
    }
    settled(app, ctx, size)
}

#[test]
fn mode_changes_keep_the_visible_passage() {
    use super::ViewMode;
    let mut app = editor();
    let ctx = Context::default();
    let size = vec2(1000.0, 500.0);
    let text = (0..90)
        .map(|n| format!("passage{n}"))
        .collect::<Vec<_>>()
        .join("\n\n");
    app.tabs[0].document = super::Document::from_text(text);
    settled(&mut app, &ctx, size);
    label(&scroll(&mut app, &ctx, 800.0, -960.0), "passage21");
    app.settings.mode = ViewMode::Preview;
    label(&settled(&mut app, &ctx, size), "passage21");
    label(&scroll(&mut app, &ctx, 400.0, -960.0), "passage41");
    for mode in [ViewMode::Split, ViewMode::Edit, ViewMode::Hybrid] {
        app.settings.mode = mode;
        let texts = settled(&mut app, &ctx, size);
        if mode == ViewMode::Edit {
            label(&texts, "83");
        } else {
            label(&texts, "passage41");
        }
    }
}

#[test]
fn hybrid_keeps_the_passage_in_a_list_with_long_links() {
    use super::ViewMode;
    use std::fmt::Write as _;

    let mut source = String::from("HEAD\n\n");
    for n in 0..120 {
        source.push_str("- ");
        if n < 60 {
            source.push_str(
                "[longlink](http://example.org/extra/extra/extra/extra/extra/extra/extra/extra/) ",
            );
        }
        writeln!(source, "row{n:03}").unwrap();
    }
    source.push_str("\nTAIL\n");

    for origin in [ViewMode::Preview, ViewMode::Edit] {
        for caret in [0, source.find("row046").unwrap()] {
            let ctx = Context::default();
            let mut app = editor();
            app.settings.mode = origin;
            app.tabs[0].document = super::Document::from_text(&source);
            let size = vec2(1000.0, 500.0);
            settled(&mut app, &ctx, size);
            let delta = if origin == ViewMode::Edit {
                -840.0
            } else {
                -960.0
            };
            scroll(&mut app, &ctx, 400.0, delta);
            super::markdown_tests::pin_caret(&ctx, &mut app, caret);
            let check = |app: &mut MdWeave, word: &str| {
                settled(app, &ctx, size);
                let output = draw(app, &ctx, size, vec![]);
                let visible = output.shapes.iter().any(|clipped| {
                    let Shape::Text(text) = &clipped.shape else {
                        return false;
                    };
                    let Some(at) = text.galley.text().find(word) else {
                        return false;
                    };
                    let format = text.galley.job.format_at_byte(egui::text::ByteIndex(at));
                    let cursor = egui::text::CCursor::new(text.galley.text()[..at].chars().count());
                    let rect = text
                        .galley
                        .pos_from_cursor(cursor)
                        .translate(text.pos.to_vec2());
                    format.color != egui::Color32::TRANSPARENT
                        && rect.height() > 1.0
                        && clipped.clip_rect.contains_rect(rect)
                });
                output.drop_without_applying_deltas();
                assert!(
                    visible,
                    "{word} missing in {:?} from {origin:?}, caret {caret}",
                    app.settings.mode
                );
            };
            check(&mut app, "row046");
            app.settings.mode = ViewMode::Hybrid;
            check(&mut app, "row046");
            scroll(&mut app, &ctx, 400.0, -168.0);
            check(&mut app, "row057");
            app.settings.mode = origin;
            check(&mut app, "row057");
        }
    }
}

#[test]
fn split_sync_follows_source_across_soft_breaks_both_ways() {
    let mut app = editor();
    let ctx = Context::default();
    let text = (0..80)
        .map(|n| format!("top{n}\n"))
        .chain((0..80).map(|n| format!("bottom{n}\n\n")))
        .collect::<String>();
    app.tabs[0].document = super::Document::from_text(text);
    settled(&mut app, &ctx, vec2(1000.0, 500.0));
    let texts = scroll(&mut app, &ctx, 200.0, -1600.0);
    label(&texts, "81");
    label(&texts, "bottom0");
    let texts = scroll(&mut app, &ctx, 800.0, -960.0);
    label(&texts, "bottom21");
    label(&texts, "123");
}

#[test]
fn split_keeps_two_editor_rows_at_minimum_size_and_maximum_zoom() {
    for &lang in Lang::ALL {
        let ctx = Context::default();
        crate::fonts::install_cjk_fallback(&ctx);
        let mut app = editor();
        app.settings.lang = Some(lang);
        app.settings.zoom = 2.5;
        app.tabs[0].document = super::Document::from_text("one\ntwo");
        let texts = settled(&mut app, &ctx, vec2(240.0, 160.0));
        label(&texts, "one\ntwo");
        label(&texts, "1");
        label(&texts, "2");
        label(&texts, "one");
    }
}

#[test]
fn plus_and_reset_keep_zoom_in_sync() {
    let mut app = editor();
    let ctx = Context::default();
    let size = vec2(800.0, 500.0);
    settled(&mut app, &ctx, size);
    for (key_code, zoom) in [(Key::Plus, 1.1), (Key::Num0, 1.0), (Key::Equals, 1.1)] {
        frame(
            &mut app,
            &ctx,
            size,
            vec![key(key_code, Modifiers::COMMAND)],
        );
        settled(&mut app, &ctx, size);
        assert!(
            (app.settings.zoom - zoom).abs() < 0.001,
            "{key_code:?} setting {}",
            app.settings.zoom
        );
        assert!(
            (ctx.zoom_factor() - zoom).abs() < 0.001,
            "{key_code:?} actual {}",
            ctx.zoom_factor()
        );
    }
}

#[test]
fn preview_commands_leave_the_hidden_editor_untouched() {
    let mut app = editor();
    let ctx = Context::default();
    let size = vec2(800.0, 500.0);
    app.settings.mode = super::ViewMode::Edit;
    settled(&mut app, &ctx, size);
    frame(&mut app, &ctx, size, vec![Event::Text("alpha".into())]);
    frame(
        &mut app,
        &ctx,
        size,
        vec![key(Key::Num2, Modifiers::COMMAND)],
    );
    assert_eq!(app.settings.mode, super::ViewMode::Preview);
    for code in [Key::B, Key::I, Key::K, Key::Backtick, Key::H, Key::Z] {
        frame(&mut app, &ctx, size, vec![key(code, Modifiers::COMMAND)]);
        frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.tabs[0].document.text(), "alpha", "{code:?}");
    }
}
