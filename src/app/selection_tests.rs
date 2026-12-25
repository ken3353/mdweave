use std::fmt::Write;

use super::tests::{central_frame, primary, texts};
use super::{tab::Tab, Document, MdWeave, ViewMode};

const SIZE: egui::Vec2 = egui::vec2(1000.0, 500.0);
const MODES: [ViewMode; 4] = [
    ViewMode::Edit,
    ViewMode::Preview,
    ViewMode::Split,
    ViewMode::Hybrid,
];

fn document() -> String {
    let mut source = String::from("# 標題 Title\n\n");
    for index in 0..10 {
        write!(
            source,
            "- 項目 item {index}\n- 第二 second {index}\n\n段落 {index} paragraph `code 碼` **bold 粗** text\nsecond line {index}\n\n> 引用 quote {index}\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\n```\ncode {index}\n```\n\n"
        )
        .unwrap();
    }
    source
}

fn app(mode: ViewMode) -> (egui::Context, MdWeave) {
    let mut app = super::tests::editor();
    app.settings.mode = mode;
    app.tabs[0] = Tab::new(Document::from_text(document()));
    let ctx = egui::Context::default();
    crate::fonts::install_bold_family(&ctx);
    crate::fonts::install_cjk_fallback(&ctx);
    (ctx, app)
}

fn run(ctx: &egui::Context, app: &mut MdWeave, events: Vec<egui::Event>) -> egui::FullOutput {
    let mut output = central_frame(app, ctx, SIZE, events);
    output.textures_delta.clear();
    output
}

fn hold(ctx: &egui::Context, app: &mut MdWeave, frames: usize) {
    for _ in 0..frames {
        run(ctx, app, Vec::new());
    }
}

fn regions(mode: ViewMode) -> Vec<egui::Rect> {
    let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE);
    if mode == ViewMode::Split {
        let (left, right) = whole.split_left_right_at_fraction(0.5);
        vec![left.shrink(4.0), right.shrink(4.0)]
    } else {
        vec![whole]
    }
}

fn press_on_title(ctx: &egui::Context, app: &mut MdWeave, region: egui::Rect) -> egui::Pos2 {
    hold(ctx, app, 4);
    let output = run(ctx, app, Vec::new());
    let title = output
        .shapes
        .iter()
        .flat_map(|clipped| texts(&clipped.shape))
        .find(|text| region.contains(text.pos) && text.galley.job.text.contains("Title"))
        .expect("title")
        .pos
        + egui::vec2(12.0, 6.0);
    run(
        ctx,
        app,
        vec![egui::Event::PointerMoved(title), primary(title, true)],
    );
    title
}

fn drag_to(ctx: &egui::Context, app: &mut MdWeave, from: egui::Pos2, to: egui::Pos2) {
    for step in 1..=4_u8 {
        let pos = from.lerp(to, f32::from(step) / 4.0);
        run(ctx, app, vec![egui::Event::PointerMoved(pos)]);
    }
}

fn copy(ctx: &egui::Context, app: &mut MdWeave) -> String {
    run(ctx, app, vec![egui::Event::Copy])
        .platform_output
        .commands
        .into_iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        })
        .unwrap_or_default()
}

fn covered_ink(ctx: &egui::Context, output: egui::FullOutput) -> (usize, Vec<egui::Rect>) {
    let selection = ctx.global_style().visuals.selection.bg_fill;
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
    let mut ink: Vec<egui::Rect> = Vec::new();
    let mut covered = Vec::new();
    let mut selected = 0;
    for primitive in &primitives {
        let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else {
            continue;
        };
        for triangle in mesh.indices.chunks_exact(3) {
            let corners =
                [triangle[0], triangle[1], triangle[2]].map(|index| mesh.vertices[index as usize]);
            let rect = egui::Rect::from_points(&corners.map(|vertex| vertex.pos))
                .intersect(primitive.clip_rect);
            if !rect.is_positive() {
                continue;
            }
            let flat = corners
                .iter()
                .all(|vertex| vertex.uv == egui::epaint::WHITE_UV);
            if flat && corners.iter().all(|vertex| vertex.color == selection) {
                selected += 1;
                covered.extend(ink.iter().copied().filter(|ink| {
                    let overlap = ink.intersect(rect);
                    overlap.width() > 4.0 && overlap.height() > 4.0
                }));
            } else if !flat && corners[0].color.a() > 0 {
                ink.push(rect);
            }
        }
    }
    (selected, covered)
}

#[test]
fn selecting_never_hides_painted_text() {
    for mode in MODES {
        for region in regions(mode) {
            let (ctx, mut app) = app(mode);
            let from = press_on_title(&ctx, &mut app, region);
            let to = region.max - egui::vec2(region.width() * 0.3, 40.0);
            drag_to(&ctx, &mut app, from, to);
            let output = run(&ctx, &mut app, Vec::new());
            let (selected, covered) = covered_ink(&ctx, output);
            assert!(selected > 0, "{mode:?} at {region:?} selected nothing");
            assert!(
                covered.is_empty(),
                "{mode:?} at {region:?} hides {covered:?}"
            );
        }
    }
}

#[test]
fn selection_follows_the_wheel_and_copies_what_scrolled_away() {
    for mode in MODES {
        for region in regions(mode) {
            let (ctx, mut app) = app(mode);
            let from = press_on_title(&ctx, &mut app, region);
            let to = region.max - egui::vec2(region.width() * 0.3, 40.0);
            drag_to(&ctx, &mut app, from, to);
            run(
                &ctx,
                &mut app,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -600.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Unknown,
                }],
            );
            hold(&ctx, &mut app, 40);
            run(&ctx, &mut app, vec![primary(to, false)]);
            let copied = copy(&ctx, &mut app);
            for part in ["itle", "item 0", "item 2"] {
                assert!(
                    copied.contains(part),
                    "{mode:?} at {region:?} lost {part:?}: {copied:?}"
                );
            }
        }
    }
}

#[test]
fn dragging_past_an_edge_scrolls_the_selection() {
    for mode in MODES {
        for region in regions(mode) {
            let (ctx, mut app) = app(mode);
            let from = press_on_title(&ctx, &mut app, region);
            let below = egui::pos2(region.center().x, region.bottom() + 100.0);
            drag_to(&ctx, &mut app, from, below);
            hold(&ctx, &mut app, 150);
            let copied = copy(&ctx, &mut app);
            assert!(
                copied.contains("item 4"),
                "{mode:?} at {region:?} did not scroll down: {copied:?}"
            );
            let above = egui::pos2(region.center().x, region.top() - 100.0);
            drag_to(&ctx, &mut app, below, above);
            hold(&ctx, &mut app, 250);
            let output = run(&ctx, &mut app, Vec::new());
            let back = output
                .shapes
                .iter()
                .flat_map(|clipped| texts(&clipped.shape))
                .any(|text| region.contains(text.pos) && text.galley.job.text.contains("Title"));
            assert!(back, "{mode:?} at {region:?} did not scroll back");
        }
    }
}

#[test]
fn preview_selection_starts_beside_a_short_line() {
    for mode in [ViewMode::Preview, ViewMode::Split] {
        let region = *regions(mode).last().unwrap();
        let (ctx, mut app) = app(mode);
        hold(&ctx, &mut app, 4);
        let output = run(&ctx, &mut app, Vec::new());
        let title = output
            .shapes
            .iter()
            .flat_map(|clipped| texts(&clipped.shape))
            .find(|text| region.contains(text.pos) && text.galley.job.text.contains("Title"))
            .expect("title");
        let from = title.pos + egui::vec2(300.0, 6.0);
        run(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(from), primary(from, true)],
        );
        let to = region.max - egui::vec2(60.0, 40.0);
        drag_to(&ctx, &mut app, from, to);
        run(&ctx, &mut app, vec![primary(to, false)]);
        let copied = copy(&ctx, &mut app);
        assert!(
            copied.contains("item 0") && !copied.contains("Title"),
            "{mode:?}: {copied:?}"
        );
    }
}
