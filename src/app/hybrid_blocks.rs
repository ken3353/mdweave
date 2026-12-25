use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::{Range, RangeInclusive};

use egui::epaint::text::cursor::CCursor;
use egui::text::LayoutJob;
use egui::{Color32, Stroke};
use egui_commonmark::{BlockLayout, CommonMarkCache, CommonMarkViewer};

use super::editing::char_to_byte;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Segment {
    range: Range<usize>,
    block: usize,
    content_end: usize,
    table: bool,
}

fn segments(text: &str) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    for (block, span) in egui_commonmark::top_level_blocks(text)
        .into_iter()
        .enumerate()
    {
        let start = if segments.is_empty() {
            0
        } else {
            text[..span.start].rfind('\n').map_or(0, |i| i + 1)
        };
        if let Some(last) = segments.last_mut() {
            if start <= last.range.start {
                last.content_end = last.content_end.max(span.end);
                continue;
            }
            last.range.end = start;
        }
        let table = matches!(
            pulldown_cmark::Parser::new_ext(
                &text[span.clone()],
                pulldown_cmark::Options::ENABLE_TABLES
            )
            .next(),
            Some(pulldown_cmark::Event::Start(pulldown_cmark::Tag::Table(_)))
        );
        segments.push(Segment {
            range: start..text.len(),
            block,
            content_end: span.end,
            table,
        });
    }
    segments
}

fn active(segments: &[Segment], selection: Range<usize>) -> Option<RangeInclusive<usize>> {
    if segments.is_empty() {
        return None;
    }
    let find = |byte: usize| {
        segments
            .partition_point(|segment| segment.range.end <= byte)
            .min(segments.len() - 1)
    };
    let (low, high) = (
        selection.start.min(selection.end),
        selection.start.max(selection.end),
    );
    let high = if high > low { high - 1 } else { high };
    Some(find(low)..=find(high))
}

fn hash<T: Hash + ?Sized>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

pub(super) fn settings_key(ui: &egui::Ui, width: f32, base: &str) -> u64 {
    let styles = &ui.style().text_styles;
    let fonts = ui.fonts(|fonts| {
        let definitions = fonts.definitions();
        hash(&format!(
            "{:?}|{:?}",
            definitions.font_data.keys().collect::<Vec<_>>(),
            definitions.families
        ))
    });
    hash(&format!(
        "{}|{}|{:?}|{:?}|{:?}|{fonts}|{base}",
        width.to_bits(),
        ui.ctx().pixels_per_point().to_bits(),
        styles.get(&egui::TextStyle::Body),
        styles.get(&egui::TextStyle::Monospace),
        ui.spacing().item_spacing,
    ))
}

#[derive(Clone, Debug, Default)]
pub(super) struct Measure {
    key: u64,
    text_hash: u64,
    layout: BlockLayout,
    pub(super) anchors: Vec<(usize, f32)>,
    segments: Vec<Segment>,
    by_source: HashMap<(u64, bool, bool), f32>,
    pixels_per_point: f32,
}

fn snap(value: f32, pixels_per_point: f32) -> f32 {
    (value * pixels_per_point).round() / pixels_per_point
}

impl Measure {
    pub(super) fn is_current(&self, key: u64) -> bool {
        self.key == key
    }

    pub(super) fn key(text: &str, settings: u64) -> u64 {
        hash(&(hash(text), settings))
    }

    pub(super) fn layout(&self) -> &BlockLayout {
        &self.layout
    }

    pub(super) fn disagrees_with(&self, rendered: &BlockLayout, pixels_per_point: f32) -> bool {
        let far = |a: f32, b: f32| (a - b).abs() * pixels_per_point > 1.01;
        rendered.blocks.len() != self.layout.blocks.len()
            || far(rendered.height, self.layout.height)
            || rendered
                .blocks
                .iter()
                .zip(&self.layout.blocks)
                .any(|(a, b)| a.src != b.src || far(a.top, b.top))
    }

    fn top(&self, segment: &Segment) -> Option<f32> {
        self.layout.blocks.get(segment.block).map(|block| block.top)
    }

    pub(super) fn store(
        &mut self,
        key: u64,
        text: &str,
        layout: BlockLayout,
        pixels_per_point: f32,
    ) {
        let segments = segments(text);
        let mut by_source = HashMap::with_capacity(segments.len());
        let last = segments.len().saturating_sub(1);
        self.key = if layout.loading { 0 } else { key };
        self.text_hash = hash(text);
        self.anchors = super::sync_scroll::anchors(&layout);
        self.layout = layout;
        self.pixels_per_point = pixels_per_point.max(0.1);
        for (index, segment) in segments.iter().enumerate() {
            let height = self.height(&segments, index);
            by_source.insert(
                (
                    hash(&text[segment.range.clone()]),
                    index == 0,
                    index == last,
                ),
                height,
            );
        }
        self.segments = segments;
        self.by_source = by_source;
    }

    fn height(&self, segments: &[Segment], index: usize) -> f32 {
        let top = self.top(&segments[index]).unwrap_or(0.0);
        let next = segments
            .get(index + 1)
            .and_then(|next| self.top(next))
            .unwrap_or(self.layout.height);
        (snap(next, self.pixels_per_point) - snap(top, self.pixels_per_point)).max(0.0)
    }

    pub(super) fn heights(
        &self,
        text: &str,
        segments: &[Segment],
        fallback: f32,
    ) -> (Vec<f32>, Vec<bool>) {
        if hash(text) == self.text_hash && segments == self.segments.as_slice() {
            let heights = (0..segments.len())
                .map(|i| self.height(segments, i))
                .collect();
            return (heights, vec![true; segments.len()]);
        }
        let last = segments.len().saturating_sub(1);
        segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                let source = &text[segment.range.clone()];
                self.by_source
                    .get(&(hash(source), index == 0, index == last))
                    .map_or_else(
                        || (fallback * source.lines().count().max(1) as f32, false),
                        |height| (*height, true),
                    )
            })
            .unzip()
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Collapsed {
    text_hash: u64,
    pub segments: Vec<Segment>,
    active: Option<RangeInclusive<usize>>,
    pub shown: Option<Range<usize>>,
    below: Option<(usize, usize)>,
    pub complete: bool,
    pub strip: bool,
}

impl Collapsed {
    pub(super) fn active_bytes(&self) -> Range<usize> {
        self.shown.clone().unwrap_or(0..usize::MAX)
    }

    pub(super) fn matches(&self, text: &str) -> bool {
        self.text_hash == hash(text)
    }
}

struct Region {
    range: Range<usize>,
    tall: Range<usize>,
    height: f32,
    hidden: bool,
}

fn first_visible(text: &str, range: Range<usize>) -> Range<usize> {
    let start = range.start;
    text[range]
        .char_indices()
        .find(|(_, c)| *c != '\n' && *c != '\r')
        .map_or(start..start, |(offset, c)| {
            start + offset..start + offset + c.len_utf8()
        })
}

struct Strip {
    regions: Vec<Region>,
    shown: Range<usize>,
    below: Option<(usize, usize)>,
}

fn table_strip(
    text: &str,
    index: usize,
    segment: &Segment,
    selection: &Range<usize>,
    height: f32,
) -> Option<Strip> {
    let line_start = |byte: usize| text[..byte].rfind('\n').map_or(0, |i| i + 1);
    let line_end = |byte: usize| {
        text.as_bytes()[byte..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(text.len(), |i| byte + i + 1)
    };
    let range = segment.range.clone();
    let low = selection
        .start
        .min(selection.end)
        .clamp(range.start, range.end);
    let high = selection
        .start
        .max(selection.end)
        .clamp(range.start, range.end);
    let content_end = segment.content_end.min(range.end);
    let after_table = line_end(content_end.saturating_sub(1).max(range.start)).min(range.end);
    if low >= after_table && text[..after_table].ends_with('\n') {
        let hidden = range.start..(after_table - 1).max(range.start);
        return Some(Strip {
            regions: vec![Region {
                range: hidden.clone(),
                tall: first_visible(text, hidden),
                height,
                hidden: true,
            }],
            shown: after_table..range.end,
            below: None,
        });
    }
    let shown_start = line_start(low).max(range.start);
    let last = if high > low { high - 1 } else { high };
    let shown_end = line_end(last.min(after_table.saturating_sub(1))).min(after_table);
    if shown_end <= shown_start {
        return None;
    }
    let mut regions = Vec::new();
    if range.start < shown_start {
        regions.push(Region {
            range: range.start..shown_start,
            tall: shown_start..shown_start,
            height: 0.0,
            hidden: true,
        });
    }
    if shown_end < range.end {
        let width = text[shown_end..].chars().next()?.len_utf8();
        let last_break = &text[shown_end..] == "\n";
        regions.push(Region {
            range: shown_end..range.end,
            tall: shown_end..shown_end + width,
            height: if last_break { height / 2.0 } else { height },
            hidden: true,
        });
    } else if !text[..shown_end].ends_with('\n') {
        if shown_start == range.start {
            return None;
        }
        return Some(Strip {
            regions: vec![Region {
                range: range.start..shown_start,
                tall: first_visible(text, range.start..shown_start),
                height,
                hidden: true,
            }],
            shown: shown_start..shown_end,
            below: None,
        });
    } else {
        regions.push(Region {
            range: shown_end - 1..shown_end,
            tall: shown_end - 1..shown_end,
            height,
            hidden: false,
        });
    }
    Some(Strip {
        regions,
        shown: shown_start..shown_end,
        below: Some((index, shown_end)),
    })
}

pub(super) fn shown_range(
    text: &str,
    segments: &[Segment],
    selection: Range<usize>,
) -> Option<Range<usize>> {
    let active = active(segments, selection.clone())?;
    let (first, last) = (*active.start(), *active.end());
    let strip = (first == last && segments[first].table)
        .then(|| table_strip(text, first, &segments[first], &selection, 0.0))
        .flatten();
    Some(strip.map_or(
        segments[first].range.start..segments[last].range.end,
        |strip| strip.shown,
    ))
}

fn apply_regions(job: &mut LayoutJob, regions: &[Region]) {
    if regions.is_empty() {
        return;
    }
    let mut sections = Vec::with_capacity(job.sections.len() + regions.len() * 3);
    let mut region = 0;
    for section in std::mem::take(&mut job.sections) {
        let (start, end) = (section.byte_range.start.0, section.byte_range.end.0);
        let mut position = start;
        while position < end {
            while region < regions.len() && regions[region].range.end <= position {
                region += 1;
            }
            let (cut, rule) = match regions.get(region) {
                Some(r) if r.range.start <= position => {
                    let cut = [r.tall.start, r.tall.end, r.range.end]
                        .into_iter()
                        .filter(|&cut| cut > position)
                        .min()
                        .unwrap_or(end)
                        .min(end);
                    let tall = r.tall.start <= position && position < r.tall.end;
                    (cut, Some((if tall { r.height } else { 0.0 }, r.hidden)))
                }
                Some(r) => (r.range.start.min(end), None),
                None => (end, None),
            };
            let mut piece = super::hybrid::section_piece(&section, position..cut);
            match rule {
                Some((height, true)) => {
                    piece.leading_space = 0.0;
                    piece.format.color = Color32::TRANSPARENT;
                    piece.format.background = Color32::TRANSPARENT;
                    piece.format.underline = Stroke::NONE;
                    piece.format.strikethrough = Stroke::NONE;
                    piece.format.line_height = Some(height);
                }
                Some((height, false)) => piece.format.line_height = Some(height),
                None => {}
            }
            sections.push(piece);
            position = cut;
        }
    }
    job.sections = sections;
}

pub(super) fn collapse(
    job: &mut LayoutJob,
    selection: Range<usize>,
    measure: &Measure,
    fallback: f32,
) -> Collapsed {
    let segments = segments(&job.text);
    let active = active(&segments, selection.clone());
    let (heights, known) = measure.heights(&job.text, &segments, fallback);

    let mut regions: Vec<Region> = segments
        .iter()
        .enumerate()
        .filter(|(index, _)| !active.as_ref().is_some_and(|active| active.contains(index)))
        .map(|(index, segment)| Region {
            range: segment.range.clone(),
            tall: first_visible(&job.text, segment.range.clone()),
            height: heights[index],
            hidden: true,
        })
        .collect();
    let mut shown = None;
    let mut below = None;
    let mut strip_segment = None;
    if let Some(active) = &active {
        let (first, last) = (*active.start(), *active.end());
        shown = Some(segments[first].range.start..segments[last].range.end);
        below = segments
            .get(last + 1)
            .map(|next| (last + 1, next.range.start));
        let strip = (first == last && segments[first].table)
            .then(|| {
                table_strip(
                    &job.text,
                    first,
                    &segments[first],
                    &selection,
                    heights[first],
                )
            })
            .flatten();
        if let Some(strip) = strip {
            strip_segment = Some(first);
            regions.extend(strip.regions);
            regions.sort_by_key(|region| region.range.start);
            shown = Some(strip.shown);
            if strip.below.is_some() {
                below = strip.below;
            }
        }
    }

    apply_regions(job, &regions);

    let complete = known.iter().enumerate().all(|(index, known)| {
        *known
            || (active
                .as_ref()
                .is_some_and(|active| active.contains(&index))
                && strip_segment != Some(index))
    });
    Collapsed {
        text_hash: hash(job.text.as_str()),
        segments,
        active,
        shown,
        below,
        complete,
        strip: strip_segment.is_some(),
    }
}

pub(super) fn measure(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    cache: &mut CommonMarkCache,
    text: &str,
    viewer: CommonMarkViewer<'_>,
) -> BlockLayout {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("hybrid_measure")
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(egui::Rect::NOTHING);
    viewer.show_blocks(&mut child, cache, text).1
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CodeMetrics {
    char_width: f32,
    row_height: f32,
    padding: egui::Vec2,
}

impl CodeMetrics {
    pub(super) fn new(ui: &egui::Ui) -> Self {
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let (char_width, row_height) =
            ui.fonts_mut(|fonts| (fonts.glyph_width(&font, '0'), fonts.row_height(&font)));
        Self {
            char_width,
            row_height,
            padding: ui.spacing().button_padding,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TableBar {
    pub rect: egui::Rect,
    pub key: egui::Id,
    pub offset: f32,
    pub max_offset: f32,
    pub ratio: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BarDrag {
    pub bar: TableBar,
    pub from: f32,
}

pub(super) struct Placement<'a> {
    output: &'a egui::text_edit::TextEditOutput,
    collapsed: &'a Collapsed,
    layout: &'a BlockLayout,
    text: &'a str,
    pixels_per_point: f32,
    starts: Vec<usize>,
    rendered: [Option<BlockLayout>; 2],
    passes: Vec<(usize, f32, egui::Rangef)>,
}

impl<'a> Placement<'a> {
    pub(super) fn new(
        output: &'a egui::text_edit::TextEditOutput,
        collapsed: &'a Collapsed,
        layout: &'a BlockLayout,
        text: &'a str,
        pixels_per_point: f32,
    ) -> Self {
        let mut starts = Vec::with_capacity(collapsed.segments.len());
        let (mut byte, mut chars) = (0, 0);
        for segment in &collapsed.segments {
            chars += text[byte..segment.range.start].chars().count();
            byte = segment.range.start;
            starts.push(chars);
        }
        let mut placement = Self {
            output,
            collapsed,
            layout,
            text,
            pixels_per_point,
            starts,
            rendered: [None, None],
            passes: Vec::new(),
        };
        placement.passes = placement.overlay_passes();
        placement
    }

    pub(super) fn below_shift(&self) -> f32 {
        self.passes
            .get(1)
            .map_or(0.0, |&(_, top, _)| top - self.output.galley_pos.y)
    }

    fn layout_for(&self, pass: usize) -> &BlockLayout {
        self.rendered[pass].as_ref().unwrap_or(self.layout)
    }

    fn galley_y(&self, byte: usize) -> f32 {
        let segments = &self.collapsed.segments;
        let index = segments
            .partition_point(|segment| segment.range.start <= byte)
            .saturating_sub(1);
        let chars = match (segments.get(index), self.starts.get(index)) {
            (Some(segment), Some(start)) if segment.range.start <= byte => {
                start + self.text[segment.range.start..byte].chars().count()
            }
            _ => self.text[..byte].chars().count(),
        };
        self.output
            .galley
            .pos_from_cursor(CCursor::new(chars))
            .top()
            + self.output.galley_pos.y
    }

    fn galley_top(&self, index: usize) -> f32 {
        match self.collapsed.segments.get(index) {
            Some(segment) => self.galley_y(segment.range.start),
            None => self.output.galley_pos.y + self.output.galley.rect.bottom(),
        }
    }

    fn render_top(&self, index: usize) -> f32 {
        self.collapsed
            .segments
            .get(index)
            .map_or(self.layout.height, |segment| self.segment_top(segment))
    }

    fn segment_top(&self, segment: &Segment) -> f32 {
        self.layout
            .blocks
            .get(segment.block)
            .map_or(self.layout.height, |block| block.top)
    }

    pub(super) fn table_bars(&self, column_left: f32) -> Vec<TableBar> {
        let mut bars = Vec::new();
        for &(pass, origin, visible) in &self.passes {
            let Some(layout) = &self.rendered[pass] else {
                continue;
            };
            for scroll in &layout.table_scrolls {
                let rect = scroll.bar.translate(egui::vec2(column_left, origin));
                let rect = rect.intersect(egui::Rect::from_x_y_ranges(rect.x_range(), visible));
                if rect.height() > 0.0 {
                    bars.push(TableBar {
                        rect,
                        key: scroll.key,
                        offset: scroll.offset,
                        max_offset: scroll.max_offset,
                        ratio: scroll.ratio,
                    });
                }
            }
        }
        bars
    }

    fn overlay_passes(&self) -> Vec<(usize, f32, egui::Rangef)> {
        let mut passes = Vec::new();
        let Some(shown) = &self.collapsed.shown else {
            return passes;
        };
        passes.push((
            0,
            self.output.galley_pos.y,
            egui::Rangef::new(f32::NEG_INFINITY, self.galley_y(shown.start)),
        ));
        if let Some((index, byte)) = self.collapsed.below {
            let top = self.galley_y(byte);
            passes.push((
                1,
                top - snap(self.render_top(index), self.pixels_per_point),
                egui::Rangef::new(top, f32::INFINITY),
            ));
        }
        passes
    }

    pub(super) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        column: egui::Rect,
        cache: &mut CommonMarkCache,
        viewer: &dyn Fn(&egui::Ui) -> CommonMarkViewer<'static>,
    ) {
        let clip = ui.clip_rect();
        for &(pass, top, visible) in &self.passes {
            let visible = egui::Rect::from_x_y_ranges(clip.x_range(), visible).intersect(clip);
            if visible.height() <= 0.0 {
                continue;
            }
            let rect = egui::Rect::from_min_max(
                egui::pos2(column.left(), top),
                egui::pos2(column.right(), f32::INFINITY),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("hybrid_render", pass))
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(visible);
            self.rendered[pass] = Some(viewer(&child).show_blocks(&mut child, cache, self.text).1);
        }
    }

    pub(super) fn into_rendered(self) -> Option<BlockLayout> {
        self.rendered.into_iter().flatten().next()
    }

    pub(super) fn shift_for(
        &self,
        heights: &[f32],
        next: Range<usize>,
        visible: egui::Rangef,
    ) -> f32 {
        let (Some(old), Some(new)) = (
            self.collapsed.active.as_ref(),
            active(&self.collapsed.segments, next),
        ) else {
            return 0.0;
        };
        if *old == new || !visible.contains(self.galley_top(*new.start())) {
            return 0.0;
        }
        (*old.start()..=*old.end())
            .filter(|index| index < new.start() && !new.contains(index))
            .filter_map(|index| {
                let edited = self.galley_top(index + 1) - self.galley_top(index);
                heights.get(index).map(|rendered| rendered - edited)
            })
            .sum()
    }

    fn locate(&self, column_left: f32, pos: egui::Pos2) -> Option<(usize, usize, egui::Pos2)> {
        let &(pass, origin, _) = self
            .passes
            .iter()
            .find(|(_, _, visible)| visible.contains(pos.y))?;
        let local = egui::pos2(pos.x - column_left, pos.y - origin);
        let index = self
            .collapsed
            .segments
            .partition_point(|segment| self.segment_top(segment) <= local.y)
            .checked_sub(1)?;
        Some((pass, index, local))
    }

    pub(super) fn link_at(&self, column_left: f32, pos: egui::Pos2) -> Option<&str> {
        let (pass, _, local) = self.locate(column_left, pos)?;
        self.layout_for(pass)
            .links
            .iter()
            .find(|link| link.rects.iter().any(|rect| rect.contains(local)))
            .map(|link| link.destination.as_str())
    }

    pub(super) fn copy_at(&self, column_left: f32, pos: egui::Pos2) -> Option<String> {
        let (pass, _, local) = self.locate(column_left, pos)?;
        self.layout_for(pass)
            .runs
            .iter()
            .find(|run| {
                run.code
                    && egui::Rect::from_min_max(
                        run.rect.right_top() - egui::vec2(32.0, 0.0),
                        run.rect.right_top() + egui::vec2(0.0, 32.0),
                    )
                    .contains(local)
            })
            .map(|run| {
                run.chunks
                    .iter()
                    .map(|(_, source)| &self.text[source.clone()])
                    .collect()
            })
    }

    fn source_in_galley(
        &self,
        run: &egui_commonmark::TextRun,
        (offset, galley): &(egui::Vec2, std::sync::Arc<egui::Galley>),
        local: egui::Pos2,
    ) -> usize {
        let hit = galley.cursor_from_pos(local.to_vec2() - *offset).index.0;
        let byte = char_to_byte(galley.job.text.as_str(), hit);
        let chunk = run
            .chunks
            .iter()
            .find(|(shown, _)| shown.contains(&byte))
            .or_else(|| {
                run.chunks
                    .iter()
                    .rev()
                    .find(|(shown, _)| shown.start <= byte)
            })
            .or(run.chunks.first());
        chunk.map_or(run.src.start, |(shown, source)| {
            let into = byte.saturating_sub(shown.start);
            let mut source = source.clone();
            let raw = &self.text[source.clone()];
            let ticks = raw.bytes().take_while(|byte| *byte == b'`').count();
            if !run.code && ticks > 0 && raw.len() >= ticks * 2 && raw.ends_with(&raw[..ticks]) {
                source.start += ticks;
                source.end -= ticks;
                let code = &self.text[source.clone()];
                if code.starts_with(' ') && code.ends_with(' ') && !code.bytes().all(|b| b == b' ')
                {
                    source.start += 1;
                    source.end -= 1;
                }
                let chars = galley.job.text[shown.start..byte.min(shown.end)]
                    .chars()
                    .count();
                return source.start + char_to_byte(&self.text[source], chars);
            }
            if shown.len() == source.len() {
                let mut at = (source.start + into).min(source.end);
                while !self.text.is_char_boundary(at) {
                    at -= 1;
                }
                at
            } else {
                let text = &self.text[source.clone()];
                source.start + char_to_byte(text, into * text.chars().count() / shown.len().max(1))
            }
        })
    }

    pub(super) fn source_at(
        &self,
        column_left: f32,
        pos: egui::Pos2,
        row_height: f32,
        code: CodeMetrics,
    ) -> Option<usize> {
        let (pass, index, local) = self.locate(column_left, pos)?;
        let segment = self.collapsed.segments[index].range.clone();
        let outside = |rect: egui::Rect| {
            let dx = (rect.left() - local.x).max(local.x - rect.right()).max(0.0);
            let dy = (rect.top() - local.y).max(local.y - rect.bottom()).max(0.0);
            dy * 1000.0 + dx
        };
        let distance = |run: &egui_commonmark::TextRun| match &run.galley {
            Some((offset, galley)) => galley
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    let rect = if index == 0 {
                        row.rect_without_leading_space()
                    } else {
                        row.rect()
                    };
                    outside(rect.translate(*offset))
                })
                .fold(f32::INFINITY, f32::min),
            None => outside(run.rect),
        };
        let run = self
            .layout_for(pass)
            .runs
            .iter()
            .filter(|run| segment.start <= run.src.start && run.src.end <= segment.end)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)));
        if let Some((run, galley)) =
            run.and_then(|run| run.galley.as_ref().map(|galley| (run, galley)))
        {
            return Some(self.source_in_galley(run, galley, local));
        }
        if let Some(run) = run.filter(|run| run.code) {
            let source = &self.text[run.src.clone()];
            let lines: Vec<(usize, &str)> = source
                .split_inclusive('\n')
                .scan(0, |offset, line| {
                    let at = *offset;
                    *offset += line.len();
                    Some((at, line.trim_end_matches(['\n', '\r'])))
                })
                .collect();
            let row = ((local.y - run.rect.top() - code.padding.y) / code.row_height)
                .floor()
                .max(0.0) as usize;
            let (offset, line) = lines.get(row.min(lines.len().saturating_sub(1)))?;
            let column = ((local.x - run.rect.left() - code.padding.x) / code.char_width)
                .round()
                .max(0.0) as usize;
            return Some(run.src.start + offset + char_to_byte(line, column));
        }
        if let Some(run) = run {
            let source = &self.text[run.src.clone()];
            let chars = source.chars().count() as f32;
            let rect = run.rect;
            let rows = (rect.height() / row_height).floor().max(1.0);
            let row = ((local.y - rect.top()) / rect.height() * rows)
                .floor()
                .clamp(0.0, rows - 1.0);
            let across = ((local.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
            let nth = (((row + across) / rows) * chars).round() as usize;
            return Some(run.src.start + char_to_byte(source, nth));
        }
        let opening = self.text[segment.clone()].lines().next().unwrap_or("");
        let fence = opening.trim_start_matches([' ', '\t']);
        if fence.starts_with("```") || fence.starts_with("~~~") {
            return Some(segment.start + opening.len());
        }
        let lines: Vec<usize> = self.text[segment.clone()]
            .split_inclusive('\n')
            .scan(segment.start, |start, line| {
                let at = *start;
                *start += line.len();
                Some((at, line))
            })
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(at, _)| at)
            .collect();
        let top = self.render_top(index);
        let height = (self.render_top(index + 1) - top).max(1.0);
        let pick = ((local.y - top) / height * lines.len() as f32)
            .floor()
            .max(0.0) as usize;
        lines
            .get(pick.min(lines.len().saturating_sub(1)))
            .copied()
            .or(Some(segment.start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RICH: &str = "# Title\n\npara\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n> quote\n\n- item\n  - nested\n\n---\n\nend\n";

    #[test]
    fn measuring_matches_a_visible_render() {
        let ctx = egui::Context::default();
        let mut cache = CommonMarkCache::default();
        let mut measured = BlockLayout::default();
        let mut visible = BlockLayout::default();
        for _ in 0..3 {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rect =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, f32::INFINITY));
                measured = measure(ui, rect, &mut cache, RICH, CommonMarkViewer::new());
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("visible")
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                visible = CommonMarkViewer::new()
                    .show_blocks(&mut child, &mut cache, RICH)
                    .1;
            });
            output.drop_without_applying_deltas();
        }
        assert!(measured.blocks.len() >= 8, "{:?}", measured.blocks);
        assert_eq!(measured.blocks, visible.blocks);
        assert!((measured.height - visible.height).abs() < 0.01);
    }

    #[test]
    fn segments_cover_the_text_and_own_their_indentation() {
        let text = "intro\n\n  # Indented heading\n\n[ref]: https://example.com\n\nlast";
        let segments = segments(text);
        assert_eq!(segments.first().map(|s| s.range.start), Some(0));
        assert_eq!(segments.last().map(|s| s.range.end), Some(text.len()));
        for pair in segments.windows(2) {
            assert_eq!(pair[0].range.end, pair[1].range.start);
        }
        let heading = text.find("  # Indented").unwrap();
        assert!(segments.iter().any(|s| s.range.start == heading));
        assert_eq!(active(&segments, heading..heading), Some(1..=1));
        assert_eq!(
            active(&segments, text.len()..text.len()),
            Some(segments.len() - 1..=segments.len() - 1)
        );
        assert_eq!(
            active(&segments, 0..text.len()),
            Some(0..=segments.len() - 1)
        );
        assert!(super::segments("").is_empty());
        assert!(active(&[], 0..0).is_none());
    }

    #[test]
    fn collapse_reserves_exactly_the_measured_heights() {
        let ctx = egui::Context::default();
        let mut cache = CommonMarkCache::default();
        let mut store = Measure::default();
        for _ in 0..3 {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let rect =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, f32::INFINITY));
                let layout = measure(ui, rect, &mut cache, RICH, CommonMarkViewer::new());
                store.store(1, RICH, layout, 1.0);
            });
            output.drop_without_applying_deltas();
        }
        let segments = segments(RICH);
        let (heights, complete) = store.heights(RICH, &segments, 10.0);
        assert!(complete.iter().all(|known| *known));
        let caret = RICH.find("para").unwrap();
        let mut job = LayoutJob::simple(
            RICH.to_owned(),
            egui::FontId::proportional(14.0),
            Color32::WHITE,
            600.0,
        );
        let collapsed = collapse(&mut job, caret..caret, &store, 10.0);
        assert_eq!(collapsed.active, Some(1..=1));
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        let top = |index: usize| {
            let chars = RICH[..segments[index].range.start].chars().count();
            galley
                .pos_from_cursor(egui::epaint::text::cursor::CCursor::new(chars))
                .top()
        };
        for (index, height) in heights.iter().enumerate().take(segments.len() - 1).skip(2) {
            let reserved = top(index + 1) - top(index);
            assert!(
                (reserved - height).abs() < 0.01,
                "segment {index}: {reserved} vs {height}"
            );
        }
        assert!((top(1) - heights[0]).abs() < 0.01);
        for section in &galley.job.sections {
            let start = section.byte_range.start.0;
            if !(segments[1].range.contains(&start)) {
                assert_eq!(section.format.color, Color32::TRANSPARENT);
            }
        }
    }
}
