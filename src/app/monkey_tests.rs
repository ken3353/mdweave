use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use egui::{Event, Modifiers, Pos2, Rect, Vec2};
use skrifa::MetadataProvider as _;

use super::tests::texts;
use super::{tab::Tab, Document, MdWeave, ViewMode};
use crate::theme::Theme;

const SIZE: Vec2 = egui::vec2(1000.0, 500.0);
const SEEDS: [u64; 2] = [0x4d50_4547_2026_1117, 0xcafe_f00d_1370_0036];

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn index(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }

    fn point(&mut self, rect: Rect) -> Pos2 {
        rect.min
            + egui::vec2(
                rect.width() * (self.index(801) + 100) as f32 / 1000.0,
                rect.height() * (self.index(801) + 100) as f32 / 1000.0,
            )
    }
}

fn document(seed: u64) -> String {
    let mut rng = Random(seed);
    let mut source = String::from("ANCHOR H會 MPEG中文\n\n");
    for index in 0..18 {
        let token = format!("H會 token{index:03} MPEG中文");
        let kind = if index < 14 { index } else { rng.index(14) };
        let block = match kind {
            0 => format!("{} {token}\n\n", "#".repeat(rng.index(6) + 1)),
            1 => format!("- {token}\n- H會 second\n  - H會 nested\n\n"),
            2 => format!("1. {token}\n2. H會 numbered\n\n"),
            3 => format!("- [ ] {token}\n- [x] H會 checked\n\n"),
            4 => format!("> {token}\n> H會 quoted **H會 bold**\n\n"),
            5 => format!("| {token} | H會 table |\n|---|---|\n| H會 cell | `H會 code` |\n\n"),
            6 => format!("```text\n{token}\nH會 code row\n```\n\n"),
            7 => format!("    {token}\n    H會 indented\n\n"),
            8 => format!("{token} `H會 inline` **H會 bold** *H會 italic* ~~H會 strike~~\n\n"),
            9 => format!("{token} [H會 link](#anchor) and <https://example.com>\n\n"),
            10 => format!("{token}  \nH會 hard break\nH會 soft break\n\n"),
            11 => format!("{token}\n\n---\n\n"),
            12 => format!("{token} {}\n\n", "H會 wrapped Latin中文 words ".repeat(8)),
            _ => format!("{token}\r\n\r\nH會 CRLF **H會 strong**\r\n\r\n"),
        };
        source.push_str(&block);
    }
    source.push_str("TAIL H會 end\n");
    source
}

#[derive(Clone, Copy, Debug)]
struct Case {
    seed: u64,
    mode: ViewMode,
    theme: Theme,
    preview: bool,
}

impl Case {
    fn pane(self) -> Rect {
        let rect = Rect::from_min_size(Pos2::ZERO, SIZE);
        if self.mode == ViewMode::Split {
            let (left, right) = rect.split_left_right_at_fraction(0.5);
            if self.preview {
                right
            } else {
                left
            }
        } else {
            rect
        }
    }

    fn editing(self) -> bool {
        !self.preview
    }
}

#[derive(Clone, Debug)]
struct Failure {
    case: Case,
    invariant: String,
    detail: String,
    source: String,
    trace: Vec<String>,
}

struct Runner {
    ctx: egui::Context,
    app: MdWeave,
    case: Case,
    source: String,
    clock: f64,
    trace: Vec<String>,
    failures: BTreeMap<String, Failure>,
    textures: HashMap<egui::TextureId, egui::ColorImage>,
    offsets: HashMap<String, f32>,
    baseline_pairs: usize,
    frames: usize,
}

impl Runner {
    fn new(case: Case, source: String) -> Self {
        let mut app = super::tests::editor();
        app.settings.mode = case.mode;
        app.settings.theme = case.theme;
        app.settings.sync_scroll = true;
        app.tabs[0] = Tab::new(Document::from_text(&source));
        app.tabs[0].editor_id = egui::Id::unique("monkey").with(case.seed);
        let ctx = egui::Context::default();
        crate::fonts::install_cjk_fallback(&ctx);
        crate::fonts::install_bold_family(&ctx);
        ctx.set_pixels_per_point(if case.seed & 1 == 0 { 1.5 } else { 1.0 });
        Self {
            ctx,
            app,
            case,
            source,
            clock: 0.0,
            trace: Vec::new(),
            failures: BTreeMap::new(),
            textures: HashMap::new(),
            offsets: HashMap::new(),
            baseline_pairs: 0,
            frames: 0,
        }
    }

    fn fail(&mut self, invariant: &str, detail: String) {
        self.failures
            .entry(invariant.into())
            .or_insert_with(|| Failure {
                case: self.case,
                invariant: invariant.into(),
                detail,
                source: self.source.clone(),
                trace: self.trace.clone(),
            });
    }

    fn frame(&mut self, mut events: Vec<Event>) -> egui::FullOutput {
        let modifiers = events
            .iter()
            .find_map(|event| match event {
                Event::PointerButton { modifiers, .. } | Event::Key { modifiers, .. } => {
                    Some(*modifiers)
                }
                _ => None,
            })
            .unwrap_or(Modifiers::NONE);
        if self.ctx.input(|input| input.modifiers) != modifiers {
            events.insert(0, Event::ModifiersChanged(modifiers));
        }
        self.clock += 1.0 / 15.0;
        self.frames += 1;
        self.trace
            .push(format!("frame {}: {events:?}", self.frames));
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                events,
                time: Some(self.clock),
                predicted_dt: 1.0 / 15.0,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
                ..Default::default()
            },
            |ui| {
                ui.set_max_size(SIZE);
                self.app.sync_visuals(ui.ctx());
                ui.ctx()
                    .all_styles_mut(|style| style.visuals.text_cursor.blink = false);
                self.app.central_area(ui);
            },
        );
        update_textures(&mut self.textures, &output.textures_delta);
        output.textures_delta.clear();
        if self.frames >= 6 && self.frames.is_multiple_of(3) {
            self.baselines(&output);
        }
        if let Some(detail) = covered_ink(&self.ctx, &output, &self.textures, self.case) {
            self.fail(
                "b: selection covers earlier ink",
                format!(
                    "{detail}; passes={}; discard={:?}",
                    output.platform_output.num_completed_passes,
                    output.platform_output.request_discard_reasons
                ),
            );
        }
        output
    }

    fn send(&mut self, events: Vec<Event>) {
        self.frame(events).drop_without_applying_deltas();
    }

    fn idle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.send(Vec::new());
        }
    }

    fn viewport(&self) -> Rect {
        let suffix = if self.case.preview {
            "preview_geom"
        } else {
            "editor_geom"
        };
        self.ctx.data(|data| {
            data.get_temp::<super::sync_scroll::PaneGeom>(self.app.tabs[0].editor_id.with(suffix))
                .map_or(self.case.pane().shrink(24.0), |geom| geom.rect)
        })
    }

    fn copy(&mut self) -> String {
        let output = self.frame(vec![Event::Copy]);
        let text = output
            .platform_output
            .commands
            .iter()
            .find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or_default()
            .to_owned();
        output.drop_without_applying_deltas();
        text
    }

    fn selection(&self) -> Option<std::ops::Range<usize>> {
        egui::text_edit::TextEditState::load(&self.ctx, self.app.tabs[0].editor_id)
            .and_then(|state| state.cursor.char_range())
            .map(|range| {
                let range = range.as_sorted_char_range();
                range.start.0..range.end.0
            })
    }

    fn check_copy(&mut self, text: &str) {
        if self.case.editing() && !self.ctx.input(|input| input.pointer.primary_down()) {
            if let Some(range) = self.selection().filter(|range| !range.is_empty()) {
                let expected: String = self.app.tabs[0]
                    .document
                    .text()
                    .chars()
                    .skip(range.start)
                    .take(range.len())
                    .collect();
                if text != expected {
                    self.fail(
                        "c: exact editor copy",
                        format!("range={range:?}; expected={expected:?}; copied={text:?}"),
                    );
                }
            }
        }
    }

    fn check_numbered_copy(&mut self, text: &str) {
        self.check_copy(text);
        let rows: Vec<usize> = text
            .split_whitespace()
            .filter_map(|word| {
                word.strip_prefix("ROW")
                    .and_then(|number| number.parse().ok())
            })
            .collect();
        if rows.windows(2).any(|pair| pair[1] != pair[0] + 1) {
            self.fail(
                "c: copy has every selected row",
                format!("copied row sequence={rows:?}; text={text:?}"),
            );
        }
    }

    fn baselines(&mut self, output: &egui::FullOutput) {
        let definitions = self.ctx.fonts(|fonts| fonts.definitions().clone());
        for clipped in &output.shapes {
            for text in texts(&clipped.shape) {
                let mut characters = text.galley.text().char_indices();
                for row in &text.galley.rows {
                    let mapped: Vec<_> = row
                        .glyphs
                        .iter()
                        .filter_map(|glyph| {
                            let (byte, _) = characters.find(|(_, chr)| *chr == glyph.chr)?;
                            let section = text.galley.job.sections.iter().find(|section| {
                                section.byte_range.start.0 <= byte
                                    && byte < section.byte_range.end.0
                            })?;
                            Some((glyph, &section.format.font_id, section.format.color.a() > 0))
                        })
                        .collect();
                    for pair in mapped
                        .windows(2)
                        .filter(|pair| pair[0].0.chr == 'H' && pair[1].0.chr == '會')
                    {
                        let clip = clipped.clip_rect.intersect(self.case.pane());
                        if pair.iter().any(|(glyph, font, visible)| {
                            !visible
                                || font.size < 4.0
                                || !visible_glyph(row, glyph, text.pos, clip)
                        }) {
                            continue;
                        }
                        let baselines: Option<Vec<_>> = pair
                            .iter()
                            .map(|(glyph, font, _)| {
                                let cache = format!("{}:{}:{}", font.family, font.size, glyph.chr);
                                let offset = self
                                    .offsets
                                    .get(&cache)
                                    .copied()
                                    .or_else(|| face_offset(&definitions, font, glyph.chr))?;
                                self.offsets.insert(cache, offset);
                                Some(glyph.pos.y + offset)
                            })
                            .collect();
                        let Some(baselines) = baselines else {
                            continue;
                        };
                        let drift = (baselines[0] - baselines[1]).abs();
                        self.baseline_pairs += 1;
                        if !drift.is_finite() || drift > 1.5 / output.pixels_per_point + 0.05 {
                            self.fail(
                                "a: mixed-script baseline",
                                format!(
                                    "fonts={:?}/{:?}; drift={drift:.3}pt; row={:?}",
                                    pair[0].1,
                                    pair[1].1,
                                    row.glyphs.iter().map(|glyph| glyph.chr).collect::<String>()
                                ),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn visible_glyph(
    row: &egui::epaint::text::PlacedRow,
    glyph: &egui::epaint::text::Glyph,
    pos: Pos2,
    clip: Rect,
) -> bool {
    let start = glyph.first_vertex as usize;
    let Some(vertices) = row.visuals.mesh.vertices.get(start..start + 4) else {
        return false;
    };
    let rect = Rect::from_points(&vertices.iter().map(|vertex| vertex.pos).collect::<Vec<_>>())
        .translate(pos.to_vec2() + row.pos.to_vec2())
        .intersect(clip);
    rect.is_positive() && vertices.iter().any(|vertex| vertex.color.a() > 0)
}

fn face_offset(definitions: &egui::FontDefinitions, font: &egui::FontId, chr: char) -> Option<f32> {
    definitions
        .families
        .get(&font.family)
        .into_iter()
        .flatten()
        .find_map(|name| {
            let data = definitions.font_data.get(name)?;
            let face = skrifa::FontRef::from_index(data.bytes(), data.index).ok()?;
            face.charmap().map(chr)?;
            Some(font.size * data.tweak.scale * data.tweak.y_offset_factor + data.tweak.y_offset)
        })
}

fn update_textures(
    textures: &mut HashMap<egui::TextureId, egui::ColorImage>,
    delta: &egui::TexturesDelta,
) {
    for (id, updates) in &delta.set {
        for update in updates {
            let egui::ImageData::Color(image) = &update.image;
            if let Some([x, y]) = update.pos {
                if let Some(texture) = textures.get_mut(id) {
                    for row in 0..image.height() {
                        let start = (y + row) * texture.width() + x;
                        texture.pixels[start..start + image.width()].copy_from_slice(
                            &image.pixels[row * image.width()..(row + 1) * image.width()],
                        );
                    }
                }
            } else {
                textures.insert(*id, image.as_ref().clone());
            }
        }
    }
}

fn weights(point: Pos2, triangle: &[egui::epaint::Vertex; 3]) -> Option<[f32; 3]> {
    let [a, b, c] = triangle.map(|vertex| vertex.pos);
    let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
    let area = cross(b - a, c - a);
    if area.abs() < 0.001 {
        return None;
    }
    let first = cross(b - point, c - point) / area;
    let second = cross(c - point, a - point) / area;
    let third = 1.0 - first - second;
    (first >= 0.0 && second >= 0.0 && third >= 0.0).then_some([first, second, third])
}

fn covered_ink(
    ctx: &egui::Context,
    output: &egui::FullOutput,
    textures: &HashMap<egui::TextureId, egui::ColorImage>,
    case: Case,
) -> Option<String> {
    let visuals = ctx.global_style().visuals.clone();
    let palette = case.theme.palette();
    let ink_colours = [
        palette.editor_fg,
        palette.accent,
        case.theme.strong(),
        visuals.weak_text_color(),
    ];
    let primitives = ctx.tessellate(output.shapes.clone(), output.pixels_per_point);
    let mut samples: BTreeMap<i32, Vec<(Pos2, bool)>> = BTreeMap::new();
    let mut covered: Vec<(Pos2, bool, Rect)> = Vec::new();
    for primitive in primitives {
        let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive else {
            continue;
        };
        let clip = primitive.clip_rect.intersect(case.pane());
        for indices in mesh.indices.chunks_exact(3) {
            let triangle =
                [indices[0], indices[1], indices[2]].map(|index| mesh.vertices[index as usize]);
            let bounds = Rect::from_points(&triangle.map(|vertex| vertex.pos)).intersect(clip);
            if !bounds.is_positive() {
                continue;
            }
            let flat = triangle
                .iter()
                .all(|vertex| vertex.uv == egui::epaint::WHITE_UV);
            let selected = flat
                && triangle
                    .iter()
                    .all(|vertex| vertex.color == visuals.selection.bg_fill);
            if selected {
                for (_, row) in
                    samples.range(bounds.top().floor() as i32..=bounds.bottom().ceil() as i32)
                {
                    for (point, decoration) in row.iter().filter(|(point, _)| {
                        bounds.contains(*point) && weights(*point, &triangle).is_some()
                    }) {
                        covered.push((*point, *decoration, bounds));
                    }
                }
            } else if triangle[0].color.a() > 200
                && (!flat || ink_colours.contains(&triangle[0].color))
            {
                covered.retain(|(point, _, _)| {
                    if !bounds.contains(*point) {
                        return true;
                    }
                    let Some(weights) = weights(*point, &triangle) else {
                        return true;
                    };
                    !flat && !opaque_texel(textures.get(&mesh.texture_id), &triangle, weights)
                });
                for barycentric in [
                    [0.6, 0.2, 0.2],
                    [0.2, 0.6, 0.2],
                    [0.2, 0.2, 0.6],
                    [0.34, 0.33, 0.33],
                ] {
                    let point = Pos2::ZERO
                        + triangle
                            .iter()
                            .zip(barycentric)
                            .map(|(vertex, weight)| vertex.pos.to_vec2() * weight)
                            .fold(Vec2::ZERO, |sum, item| sum + item);
                    if !bounds.contains(point) {
                        continue;
                    }
                    if !flat
                        && !opaque_texel(textures.get(&mesh.texture_id), &triangle, barycentric)
                    {
                        continue;
                    }
                    samples
                        .entry(point.y.floor() as i32)
                        .or_default()
                        .push((point, flat));
                }
            }
        }
    }
    covered.first().map(|(point, decoration, bounds)| {
        format!(
            "final opaque selection covers earlier {} at {point:?}; triangle={bounds:?}",
            if *decoration {
                "bullet/quote/decorative ink"
            } else {
                "glyph ink"
            }
        )
    })
}

fn opaque_texel(
    texture: Option<&egui::ColorImage>,
    triangle: &[egui::epaint::Vertex; 3],
    weights: [f32; 3],
) -> bool {
    let Some(texture) = texture else { return false };
    let uv = triangle
        .iter()
        .zip(weights)
        .map(|(vertex, weight)| vertex.uv.to_vec2() * weight)
        .fold(Vec2::ZERO, |sum, item| sum + item);
    let x = (uv.x * texture.width() as f32) as usize;
    let y = (uv.y * texture.height() as f32) as usize;
    x < texture.width() && y < texture.height() && texture[(x, y)].a() >= 160
}

#[test]
fn occlusion_oracle_rejects_late_selection_fill() {
    for decoration in [false, true] {
        for late in [false, true] {
            let case = Case {
                seed: SEEDS[0],
                mode: ViewMode::Preview,
                theme: Theme::Light,
                preview: true,
            };
            let ctx = egui::Context::default();
            case.theme.apply(&ctx);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let fill = |ui: &egui::Ui| {
                    ui.painter().rect_filled(
                        Rect::from_min_max(egui::pos2(10.0, 10.0), egui::pos2(100.0, 40.0)),
                        0.0,
                        ui.visuals().selection.bg_fill,
                    );
                };
                if !late {
                    fill(ui);
                }
                if decoration {
                    ui.painter().circle_filled(
                        egui::pos2(30.0, 25.0),
                        5.0,
                        case.theme.palette().accent,
                    );
                    ui.painter().line_segment(
                        [egui::pos2(50.0, 15.0), egui::pos2(50.0, 35.0)],
                        egui::Stroke::new(3.0, case.theme.palette().accent),
                    );
                } else {
                    ui.painter().text(
                        egui::pos2(12.0, 12.0),
                        egui::Align2::LEFT_TOP,
                        "HHHH",
                        egui::FontId::monospace(20.0),
                        case.theme.palette().editor_fg,
                    );
                }
                if late {
                    fill(ui);
                }
            });
            let mut textures = HashMap::new();
            update_textures(&mut textures, &output.textures_delta);
            output.textures_delta.clear();
            let covered = covered_ink(&ctx, &output, &textures, case).is_some();
            output.drop_without_applying_deltas();
            assert_eq!(covered, late, "decoration={decoration}; late={late}");
        }
    }
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    }
}

fn wheel(delta: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, delta),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    }
}

fn marker(output: &egui::FullOutput, token: &str, pane: Rect) -> Option<f32> {
    output
        .shapes
        .iter()
        .flat_map(|clipped| texts(&clipped.shape))
        .filter(|text| pane.x_range().contains(text.pos.x))
        .find_map(|text| {
            let index = text.galley.text().find(token)?;
            let chars = text.galley.text()[..index].chars().count();
            Some(
                text.pos.y
                    + text
                        .galley
                        .pos_from_cursor(egui::text::CCursor::new(chars))
                        .top(),
            )
        })
}

fn token_point(output: &egui::FullOutput, token: &str, pane: Rect) -> Option<Pos2> {
    output
        .shapes
        .iter()
        .flat_map(|clipped| texts(&clipped.shape))
        .flat_map(|text| {
            text.galley
                .text()
                .match_indices(token)
                .filter_map(move |(byte, _)| {
                    let chars = text.galley.text()[..byte].chars().count();
                    let rect = text
                        .galley
                        .pos_from_cursor(egui::text::CCursor::new(chars))
                        .translate(text.pos.to_vec2());
                    let point = rect.center() + egui::vec2(1.0, 0.0);
                    pane.contains(point).then_some(point)
                })
        })
        .min_by(|a, b| {
            (a.y - pane.center().y)
                .abs()
                .total_cmp(&(b.y - pane.center().y).abs())
        })
}
fn drag_start(runner: &mut Runner, from: Pos2, to: Pos2) {
    runner.send(vec![Event::PointerMoved(from)]);
    runner.send(vec![button(from, true, Modifiers::NONE)]);
    runner.send(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
    runner.send(vec![Event::PointerMoved(to)]);
    runner.idle(2);
}

fn directed(case: Case) -> Runner {
    let source = (0..18).fold(String::new(), |mut source, index| {
        write!(source, "ROW{index:03} H會 plain text\n\n").unwrap();
        source
    });
    let mut runner = Runner::new(case, source);
    runner.idle(6);
    let viewport = runner.viewport();
    let suffix = if case.preview {
        "preview_geom"
    } else {
        "editor_geom"
    };
    let room = runner.ctx.data(|data| {
        data.get_temp::<super::sync_scroll::PaneGeom>(runner.app.tabs[0].editor_id.with(suffix))
            .map_or(0.0, |geom| geom.max_offset())
    });
    if room < 220.0 {
        return runner;
    }
    let output = runner.frame(Vec::new());
    let from = token_point(&output, "ROW000", runner.case.pane()).expect("visible ROW000");
    output.drop_without_applying_deltas();
    let to = egui::pos2(from.x + 110.0, viewport.top() + viewport.height() * 0.6);
    drag_start(&mut runner, from, to);
    let initial = runner.copy();
    runner.check_numbered_copy(&initial);
    if initial.is_empty() {
        runner.fail(
            "c: selection established",
            format!("mouse drag {from:?}->{to:?} copied nothing"),
        );
    }
    let output = runner.frame(Vec::new());
    let before = marker(&output, "ROW000", runner.case.pane());
    output.drop_without_applying_deltas();
    runner.send(vec![wheel(-200.0)]);
    runner.idle(4);
    let output = runner.frame(Vec::new());
    let after = marker(&output, "ROW000", runner.case.pane());
    output.drop_without_applying_deltas();
    if !moved(before, after, -1.0) {
        runner.fail(
            "c: wheel while selecting",
            format!("held Primary; wheel -200pt; ROW000 y {before:?}->{after:?}"),
        );
    }
    let extended = runner.copy();
    runner.check_numbered_copy(&extended);
    if !initial.is_empty() && !extended.starts_with(&initial) {
        runner.fail(
            "c: selection survives wheel",
            format!("initial={initial:?}; after wheel={extended:?}"),
        );
    }
    if moved(before, after, -1.0) && extended.chars().count() <= initial.chars().count() {
        runner.fail("c: selection extends with wheel", format!("scroll moved but selection did not extend: initial={initial:?}; after={extended:?}"));
    }
    edge_probe(&mut runner, to, false);
    runner.send(vec![button(to, false, Modifiers::NONE)]);
    let copied = runner.copy();
    runner.check_numbered_copy(&copied);
    if !initial.is_empty() && !copied.starts_with(&initial) {
        runner.fail(
            "c: offscreen copy retains anchor",
            format!("anchor selection={initial:?}; final copy={copied:?}"),
        );
    }
    runner.send(vec![Event::PointerMoved(viewport.center()), wheel(-500.0)]);
    runner.idle(4);
    let output = runner.frame(Vec::new());
    let start = token_point(&output, "ROW", viewport).expect("visible top-drag text");
    output.drop_without_applying_deltas();
    drag_start(&mut runner, start, start - egui::vec2(0.0, 40.0));
    edge_probe(&mut runner, start, true);
    runner.send(vec![button(start, false, Modifiers::NONE)]);
    runner
}

fn moved(before: Option<f32>, after: Option<f32>, direction: f32) -> bool {
    match (before, after) {
        (Some(a), Some(b)) => (b - a) * direction > 2.0,
        (Some(_), None) => true,
        _ => false,
    }
}

fn edge_probe(runner: &mut Runner, point: Pos2, top: bool) {
    let viewport = runner.viewport();
    let output = runner.frame(Vec::new());
    let reference = output
        .shapes
        .iter()
        .flat_map(|clipped| texts(&clipped.shape))
        .filter(|text| runner.case.pane().x_range().contains(text.pos.x))
        .flat_map(|text| text.galley.text().split_whitespace())
        .find(|word| word.starts_with("ROW"))
        .map_or_else(|| "ROW000".into(), str::to_owned);
    let before = marker(&output, &reference, runner.case.pane());
    output.drop_without_applying_deltas();
    let selected_before = runner.copy();
    let beyond = egui::pos2(
        point.x,
        if top {
            viewport.top() - 30.0
        } else {
            viewport.bottom() + 30.0
        },
    );
    runner.send(vec![Event::PointerMoved(beyond)]);
    runner.idle(4);
    let output = runner.frame(Vec::new());
    let after = marker(&output, &reference, runner.case.pane());
    output.drop_without_applying_deltas();
    let scrolled = moved(before, after, if top { 1.0 } else { -1.0 });
    if !scrolled {
        runner.fail(if top { "c: top edge auto-scroll" } else { "c: bottom edge auto-scroll" }, format!("hold Primary at {beyond:?} for 4 frames (0.267s); {reference} y {before:?}->{after:?}"));
    }
    let selected_after = runner.copy();
    runner.check_numbered_copy(&selected_after);
    if scrolled && selected_after.chars().count() <= selected_before.chars().count() {
        runner.fail(
            "c: edge scrolling extends selection",
            format!("top={top}; before={selected_before:?}; after={selected_after:?}"),
        );
    }
}

fn random_walk(case: Case) -> Runner {
    let mut runner = Runner::new(case, document(case.seed));
    let mut rng = Random(case.seed);
    runner.idle(6);
    for _ in 0..3 {
        let position = runner.viewport().center();
        runner.send(vec![Event::PointerMoved(position), wheel(-300.0)]);
        runner.idle(2);
    }
    runner.send(vec![wheel(100_000.0)]);
    runner.idle(2);
    let mut down = false;
    let mut position = runner.viewport().center();
    for index in 0..12 {
        position = rng.point(runner.viewport().shrink(8.0));
        let action = if index < 10 { index } else { rng.index(10) };
        match action {
            0 => {
                runner.send(vec![
                    Event::PointerMoved(position),
                    button(position, true, Modifiers::NONE),
                ]);
                down = true;
            }
            1 => runner.send(vec![Event::PointerMoved(position)]),
            2 => runner.send(vec![wheel(if rng.index(2) == 0 { -180.0 } else { 120.0 })]),
            3 => {
                let rect = runner.viewport();
                let edge = egui::pos2(
                    position.x,
                    if rng.index(2) == 0 {
                        rect.top() - 24.0
                    } else {
                        rect.bottom() + 24.0
                    },
                );
                runner.send(vec![Event::PointerMoved(edge)]);
                runner.idle(2);
            }
            4 => {
                runner.send(vec![button(position, false, Modifiers::NONE)]);
                down = false;
            }
            5 => {
                for _ in 0..2 {
                    runner.send(vec![
                        Event::PointerMoved(position),
                        button(position, true, Modifiers::NONE),
                    ]);
                    runner.send(vec![button(position, false, Modifiers::NONE)]);
                }
            }
            6 => {
                runner.send(vec![
                    Event::PointerMoved(position),
                    button(position, true, Modifiers::SHIFT),
                ]);
                runner.send(vec![button(position, false, Modifiers::SHIFT)]);
            }
            7 => {
                let copied = runner.copy();
                runner.check_copy(&copied);
            }
            8 if case.editing() => {
                runner.send(vec![Event::Text(format!("H會typed{}", rng.index(100)))]);
            }
            _ => runner.idle(rng.index(4) + 1),
        }
    }
    if down {
        runner.send(vec![button(position, false, Modifiers::NONE)]);
    }
    runner.send(vec![Event::PointerGone]);
    let mut immediate = 0;
    for _ in 0..8 {
        let output = runner.frame(Vec::new());
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |viewport| viewport.repaint_delay);
        immediate = if delay.is_zero() { immediate + 1 } else { 0 };
        output.drop_without_applying_deltas();
    }
    if immediate >= 6 {
        runner.fail(
            "no endless repaint",
            format!(
                "{immediate} consecutive immediate repaint requests after release and PointerGone"
            ),
        );
    }
    if runner.baseline_pairs == 0 {
        runner.fail("a: baseline coverage", "no H會 witness was rendered".into());
    }
    runner
}

fn write_report(failures: &[Failure], cases: usize, frames: usize, pairs: usize) {
    let mut report = format!("# Monkey failure trace\n\n{cases} cases; {frames} frames; {pairs} visible baseline pairs; {} unexpected failures. Inputs use 15 Hz, alternating seeds {SEEDS:x?}, and 1x/1.5x DPI. Each entry is the first failing input prefix.\\r in a document means a carriage return.\n", failures.len());
    for failure in failures {
        let case = failure.case;
        writeln!(report, "\n## Seed {:016x}, {:?}, {:?}, {}: {}\n\n{}\n\n<details><summary>Reproduction document</summary>\n\n````markdown\n{}\n````\n\n</details>\n\n<details><summary>Input prefix</summary>\n\n```text\n{}\n```\n\n</details>", case.seed, case.mode, case.theme, if case.preview { "preview pane" } else { "editor pane" }, failure.invariant, failure.detail, failure.source.replace('\r', "\\r"), failure.trace.join("\n")).unwrap();
    }
    std::fs::create_dir_all("target/monkey").unwrap();
    std::fs::write("target/monkey/checker-failures.md", report).unwrap();
}

#[test]
fn seeded_all_modes_all_themes() {
    let seeds = std::env::var("MDWEAVE_MONKEY_SEED").map_or_else(
        |_| SEEDS.to_vec(),
        |value| {
            vec![u64::from_str_radix(value.trim_start_matches("0x"), 16)
                .expect("hexadecimal nonzero seed")]
        },
    );
    assert!(seeds.iter().all(|seed| *seed != 0));
    let mut failures = Vec::new();
    let mut cases = 0;
    let mut frames = 0;
    let mut pairs = 0;
    {
        for mode in [
            ViewMode::Edit,
            ViewMode::Preview,
            ViewMode::Split,
            ViewMode::Hybrid,
        ] {
            for (theme_index, &theme) in Theme::ALL.iter().enumerate() {
                let seed = seeds[theme_index % seeds.len()];
                let panes: &[bool] = match mode {
                    ViewMode::Preview => &[true],
                    ViewMode::Split => &[false, true],
                    _ => &[false],
                };
                for &preview in panes {
                    let case = Case {
                        seed,
                        mode,
                        theme,
                        preview,
                    };
                    if std::env::var("MDWEAVE_MONKEY_CASE")
                        .is_ok_and(|value| value != format!("{mode:?}/{theme:?}/{preview}"))
                    {
                        continue;
                    }
                    cases += 1;
                    for (name, exercise) in [
                        ("directed", directed as fn(Case) -> Runner),
                        ("random", random_walk as fn(Case) -> Runner),
                    ] {
                        match catch_unwind(AssertUnwindSafe(|| exercise(case))) {
                            Ok(runner) => {
                                frames += runner.frames;
                                pairs += runner.baseline_pairs;
                                failures.extend(runner.failures.into_values());
                            }
                            Err(payload) => failures.push(Failure {
                                case,
                                invariant: "no panic".into(),
                                detail: format!(
                                    "{name}: {}",
                                    payload
                                        .downcast_ref::<String>()
                                        .map(String::as_str)
                                        .or_else(|| payload.downcast_ref::<&str>().copied())
                                        .unwrap_or("non-string panic")
                                ),
                                source: document(seed),
                                trace: vec![format!("replay {name}({case:?})")],
                            }),
                        }
                    }
                }
            }
        }
    }
    if !failures.is_empty() {
        write_report(&failures, cases, frames, pairs);
    }
    assert!(
        failures.is_empty(),
        "{} invariant failures; see target/monkey/checker-failures.md",
        failures.len()
    );
}
