use std::borrow::ToOwned;
use std::iter::Peekable;
use std::ops::Range;

use crate::{CommonMarkCache, CommonMarkOptions};

#[cfg(feature = "regex")]
use egui::RichText;
use egui::emath::GuiRounding as _;
use egui::{self, Id, Pos2, TextStyle, Ui};

use crate::{List, newline, spacer};
use egui_commonmark_backend::elements::*;
use egui_commonmark_backend::misc::*;
use egui_commonmark_backend::pulldown::*;
#[cfg(feature = "regex")]
use egui_commonmark_backend::search::{
    apply_search_highlights, chunked_search_intervals, search_intervals,
};
use pulldown_cmark::{CowStr, HeadingLevel};

struct Newline {
    should_not_start_newline_forced: bool,
    should_start_newline: bool,
    should_end_newline: bool,
    should_end_newline_forced: bool,
}

impl Default for Newline {
    fn default() -> Self {
        Self {
            should_not_start_newline_forced: true,
            should_start_newline: true,
            should_end_newline: true,
            should_end_newline_forced: true,
        }
    }
}

impl Newline {
    pub fn can_insert_end(&self) -> bool {
        self.should_end_newline && self.should_end_newline_forced
    }

    pub fn can_insert_start(&self) -> bool {
        self.should_start_newline && !self.should_not_start_newline_forced
    }

    pub fn try_insert_start(&self, ui: &mut Ui) {
        if self.can_insert_start() {
            newline(ui);
        }
    }

    pub fn try_insert_end(&self, ui: &mut Ui) {
        if self.can_insert_end() {
            newline(ui);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockSpan {
    pub src: Range<usize>,
    pub top: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub src: Range<usize>,
    pub rect: egui::Rect,
    pub code: bool,
    pub galley: Option<(egui::Vec2, std::sync::Arc<egui::Galley>)>,
    pub chunks: Vec<(Range<usize>, Range<usize>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableScroll {
    pub bar: egui::Rect,
    pub key: Id,
    pub offset: f32,
    pub max_offset: f32,
    pub ratio: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkRun {
    pub rects: Vec<egui::Rect>,
    pub destination: String,
}

pub fn take_fills(job: &mut egui::text::LayoutJob) -> Vec<egui::Color32> {
    job.sections
        .iter_mut()
        .map(|section| {
            std::mem::replace(&mut section.format.background, egui::Color32::TRANSPARENT)
        })
        .collect()
}

pub fn paint_fills(
    painter: &egui::Painter,
    pos: Pos2,
    galley: &egui::Galley,
    fills: &[egui::Color32],
) {
    let sections = &galley.job.sections;
    let mut chars = galley.job.text.char_indices();
    let mut section = 0;
    for placed in &galley.rows {
        let origin = pos.to_vec2() + placed.pos.to_vec2();
        let mut run: Option<(egui::Rect, egui::Color32)> = None;
        for glyph in &placed.row.glyphs {
            let Some((byte, _)) = chars.find(|(_, chr)| *chr == glyph.chr) else {
                break;
            };
            while sections
                .get(section)
                .is_some_and(|section| section.byte_range.end.0 <= byte)
            {
                section += 1;
            }
            let Some(format) = sections.get(section).map(|section| &section.format) else {
                break;
            };
            let fill = fills
                .get(section)
                .copied()
                .unwrap_or(egui::Color32::TRANSPARENT);
            let top = glyph.pos.y
                - glyph.font_face_ascent
                - (glyph.font_height - glyph.font_face_height) / 2.0;
            let rect = egui::Rect::from_min_size(egui::pos2(glyph.pos.x, top), glyph.size())
                .expand(format.expand_bg)
                .translate(origin);
            run = match run {
                Some((mut last, color)) if color == fill => {
                    last.max.x = rect.max.x;
                    Some((last, color))
                }
                other => {
                    if let Some((rect, fill)) = other {
                        painter.rect_filled(rect, 0.0, fill);
                    }
                    (fill != egui::Color32::TRANSPARENT).then_some((rect, fill))
                }
            };
        }
        if let Some((rect, fill)) = run {
            painter.rect_filled(rect, 0.0, fill);
        }
    }
}

fn label(ui: &mut Ui, text: impl Into<egui::WidgetText>, link: bool) -> egui::Response {
    use egui::text_selection::LabelSelectionState;

    let job =
        text.into()
            .into_layout_job(ui.style(), egui::FontSelection::Default, ui.text_valign());
    let mut job = std::sync::Arc::unwrap_or_clone(job);
    let fills = take_fills(&mut job);
    let mut widget = egui::Label::new(job);
    if link {
        widget = widget.sense(egui::Sense::click());
    }
    let (pos, galley, response) = widget.layout_in_ui(ui);
    let role = if link {
        egui::Role::Link
    } else {
        egui::Role::Label
    };
    response.widget_info(|| egui::WidgetInfo::labeled(role, ui.is_enabled(), galley.text()));
    let visible = ui.is_rect_visible(response.rect);
    let selectable = ui.style().interaction.selectable_labels;
    let selecting = selectable
        && ui
            .ctx()
            .plugin::<LabelSelectionState>()
            .lock()
            .has_selection();
    if !visible && !selecting {
        return response;
    }
    let color = if link {
        ui.visuals().hyperlink_color
    } else {
        ui.visuals().text_color()
    };
    let underline = if link && (response.hovered() || response.has_focus()) {
        egui::Stroke::new(ui.style().interact(&response).fg_stroke.width, color)
    } else {
        egui::Stroke::NONE
    };
    if visible {
        paint_fills(ui.painter(), pos, &galley, &fills);
    }
    if selectable {
        let blank = galley.rows.last().map_or(egui::Rect::NOTHING, |row| {
            let row = row.rect().translate(pos.to_vec2());
            egui::Rect::from_min_max(
                row.right_top(),
                egui::pos2(ui.max_rect().right(), row.bottom()),
            )
        });
        select(ui, &response, pos, galley, color, underline, visible);
        if blank.is_positive() {
            let mut sense = egui::Sense::click_and_drag();
            sense -= egui::Sense::FOCUSABLE;
            let reach = ui.interact(blank, response.id.with("blank"), sense);
            let font = TextStyle::Body.resolve(ui.style());
            let empty = ui.fonts_mut(|fonts| fonts.layout_no_wrap(String::new(), font, color));
            let stroke = egui::Stroke::NONE;
            select(ui, &reach, blank.left_top(), empty, color, stroke, visible);
        }
    } else {
        ui.painter()
            .add(egui::epaint::TextShape::new(pos, galley, color).with_underline(underline));
    }
    if link && visible && response.hovered() {
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn select(
    ui: &mut Ui,
    response: &egui::Response,
    pos: Pos2,
    galley: std::sync::Arc<egui::Galley>,
    color: egui::Color32,
    underline: egui::Stroke,
    visible: bool,
) {
    use egui::text_selection::LabelSelectionState;

    if visible {
        LabelSelectionState::label_text_selection(ui, response, pos, galley, color, underline);
        return;
    }
    let clip = ui.clip_rect();
    let shape = egui::layers::ShapeIdx(next_shape(ui));
    ui.set_clip_rect(egui::Rect::EVERYTHING);
    LabelSelectionState::label_text_selection(ui, response, pos, galley, color, underline);
    ui.painter().set(shape, egui::Shape::Noop);
    ui.set_clip_rect(clip);
}

fn next_shape(ui: &Ui) -> usize {
    ui.ctx().graphics(|graphics| {
        graphics
            .get(ui.layer_id())
            .map_or(0, |list| list.next_idx().0)
    })
}

fn painted_galley(
    ui: &Ui,
    from: usize,
    text: &str,
) -> Option<(Pos2, std::sync::Arc<egui::Galley>)> {
    ui.ctx().graphics(|graphics| {
        graphics
            .get(ui.layer_id())?
            .all_entries()
            .skip(from)
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(shape) if shape.galley.job.text == text => {
                    Some((shape.pos, shape.galley.clone()))
                }
                _ => None,
            })
    })
}

fn predict_label_galley(
    ui: &Ui,
    text: egui::RichText,
) -> Option<(Pos2, std::sync::Arc<egui::Galley>)> {
    let available_width = ui.available_width();
    let wrapping = ui.wrap_mode() == egui::TextWrapMode::Wrap
        && ui.layout().main_dir() == egui::Direction::LeftToRight
        && ui.layout().main_wrap()
        && available_width.is_finite();
    if !wrapping {
        return None;
    }
    let mut job = std::sync::Arc::unwrap_or_clone(egui::WidgetText::from(text).into_layout_job(
        ui.style(),
        egui::FontSelection::Default,
        ui.text_valign(),
    ));
    job.wrap.max_width = available_width;
    job.first_row_min_height = ui.cursor().height();
    job.halign = egui::Align::Min;
    job.justify = false;
    if let Some(first) = job.sections.first_mut() {
        first.leading_space = available_width - ui.available_size_before_wrap().x;
    }
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    Some((egui::pos2(ui.max_rect().left(), ui.cursor().top()), galley))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockLayout {
    pub blocks: Vec<BlockSpan>,
    pub height: f32,
    pub runs: Vec<TextRun>,
    pub links: Vec<LinkRun>,
    pub table_scrolls: Vec<TableScroll>,
    pub loading: bool,
}

fn is_new_top_level(span: &Range<usize>, previous_end: usize) -> bool {
    span.start >= previous_end && span.end > span.start
}

pub fn top_level_blocks(text: &str) -> Vec<Range<usize>> {
    let mut blocks = Vec::new();
    let mut end = 0;
    for (_, span) in pulldown_cmark::Parser::new_ext(text, parser_options_extras(false, false))
        .into_offset_iter()
    {
        if is_new_top_level(&span, end) {
            end = span.end;
            blocks.push(span);
        }
    }
    blocks
}

#[derive(Default)]
struct DefinitionList {
    is_first_item: bool,
    is_def_list_def: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Fresh,
    Open,
    Closed,
}

#[derive(Default)]
struct InlineDepth {
    strong: usize,
    emphasis: usize,
    strikethrough: usize,
}

pub struct CommonMarkViewerInternal {
    bold_family: Option<egui::FontFamily>,
    curr_table: usize,
    text_style: Style,
    inline_depth: InlineDepth,
    list: List,
    marker: egui::Rect,
    row: Option<Row>,
    after_blank: Vec<Range<usize>>,
    link: Option<Link>,
    image: Option<Image>,
    line: Newline,
    code_block: Option<CodeBlock>,
    html_block: String,
    is_list_item: bool,
    def_list: DefinitionList,
    is_table: bool,
    table_alignments: Vec<pulldown_cmark::Alignment>,
    is_blockquote: bool,
    checkbox_events: Vec<CheckboxClickEvent>,
    deferred_scroll_to_heading: Option<String>,
    any_image_loading: bool,
    want_scroll_to_active_match: bool,
    content_origin_y: f32,
    search_match_ys_scratch: Vec<(usize, f32)>,
    block_layout: Option<BlockLayout>,
    content_origin_x: f32,
    top_level_end: usize,
}

pub(crate) struct CheckboxClickEvent {
    pub(crate) checked: bool,
    pub(crate) span: Range<usize>,
}

impl CommonMarkViewerInternal {
    pub fn new(bold_family: Option<egui::FontFamily>) -> Self {
        Self {
            bold_family,
            curr_table: 0,
            text_style: Style::default(),
            inline_depth: InlineDepth::default(),
            list: List::default(),
            marker: egui::Rect::NOTHING,
            row: None,
            after_blank: Vec::new(),
            link: None,
            image: None,
            line: Newline::default(),
            is_list_item: false,
            def_list: Default::default(),
            code_block: None,
            html_block: String::new(),
            is_table: false,
            table_alignments: Vec::new(),
            is_blockquote: false,
            checkbox_events: Vec::new(),
            deferred_scroll_to_heading: None,
            any_image_loading: false,
            want_scroll_to_active_match: false,
            content_origin_y: 0.0,
            search_match_ys_scratch: Vec::new(),
            block_layout: None,
            content_origin_x: 0.0,
            top_level_end: 0,
        }
    }

    pub(crate) fn record_blocks(&mut self) {
        self.block_layout = Some(BlockLayout::default());
        self.top_level_end = 0;
    }

    pub(crate) fn take_block_layout(&mut self) -> BlockLayout {
        self.block_layout.take().unwrap_or_default()
    }

    fn follows_blank_line(&self, at: usize) -> bool {
        let index = self.after_blank.partition_point(|line| line.end <= at);
        self.after_blank
            .get(index)
            .is_some_and(|line| line.contains(&at))
    }

    fn start_nested_block(&mut self, ui: &mut Ui, at: usize) -> bool {
        let Some(row) = self.row else {
            return false;
        };
        self.row = Some(Row::Fresh);
        if row != Row::Fresh {
            newline(ui);
            if self.follows_blank_line(at) {
                newline(ui);
            }
        }
        true
    }

    fn end_nested_block(&mut self) -> bool {
        if self.row.is_none() {
            return false;
        }
        self.row = Some(Row::Closed);
        true
    }

    fn continue_row(&mut self, ui: &mut Ui) {
        if self.row == Some(Row::Closed) {
            newline(ui);
        }
        self.row = self.row.map(|_| Row::Open);
    }
}

fn lines_after_blank(text: &str) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut blank = false;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        if line.trim_start_matches([' ', '\t', '>']).trim().is_empty() {
            blank = true;
        } else {
            if blank {
                lines.push(start..end);
            }
            blank = false;
        }
        start = end;
    }
    lines
}

fn nested_events<'e>(
    events: &mut impl Iterator<Item = EventIteratorItem<'e>>,
    start: impl Fn(&pulldown_cmark::Tag) -> bool,
    end: impl Fn(&pulldown_cmark::TagEnd) -> bool,
) -> Vec<(pulldown_cmark::Event<'e>, Range<usize>)> {
    let mut depth = 1usize;
    let mut nested = Vec::new();
    for (_, (event, span)) in events {
        match &event {
            pulldown_cmark::Event::Start(tag) if start(tag) => depth += 1,
            pulldown_cmark::Event::End(tag) if end(tag) => depth -= 1,
            _ => {}
        }
        nested.push((event, span));
        if depth == 0 {
            break;
        }
    }
    nested
}

fn parser_options_extras(
    is_math_enabled: bool,
    is_scroll_to_heading_enabled: bool,
) -> pulldown_cmark::Options {
    let mut result = parser_options();
    if is_math_enabled {
        result |= pulldown_cmark::Options::ENABLE_MATH;
    }
    if is_scroll_to_heading_enabled {
        result |= pulldown_cmark::Options::ENABLE_HEADING_ATTRIBUTES;
    }
    result
}

#[cfg(all(test, feature = "regex"))]
static FULL_RENDER_COUNTS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<Id, usize>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

impl CommonMarkViewerInternal {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
        split_points_id: Option<Id>,
    ) -> (egui::InnerResponse<()>, Vec<CheckboxClickEvent>) {
        #[cfg(all(test, feature = "regex"))]
        if let Some(sid) = split_points_id {
            *FULL_RENDER_COUNTS.lock().unwrap().entry(sid).or_insert(0) += 1;
        }

        let max_width = options.max_width(ui);

        let record_id: Option<Id> = split_points_id.or_else(|| {
            options.source_id.and_then(|id| {
                let vc = viewer_cache(cache, &id);
                let needs_rebuild =
                    vc.split_points.is_empty() || (vc.available_size.x - max_width).abs() > 0.5;
                if needs_rebuild {
                    vc.split_points.clear();
                    vc.heading_y_positions.clear();
                    vc.available_size.x = max_width;
                    Some(id)
                } else {
                    None
                }
            })
        });

        self.any_image_loading = false;

        #[cfg(feature = "regex")]
        {
            let scroll_source_id = split_points_id.or(options.source_id);
            self.want_scroll_to_active_match = scroll_source_id.is_some_and(|id| {
                viewer_cache(cache, &id)
                    .search_cache
                    .take_pending_scroll_to_active_match()
            });
            self.search_match_ys_scratch.clear();
        }

        let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);

        let re = ui.allocate_ui_with_layout(egui::vec2(max_width, 0.0), layout, |ui| {
            reading_style(ui);
            let height = ui.text_style_height(&TextStyle::Body);
            ui.set_row_height(height);

            let content_origin_y = self.full_render(cache, options, text, record_id, max_width, ui);
            if let Some(layout) = self.block_layout.as_mut() {
                layout.height = ui.min_rect().bottom() - content_origin_y;
                layout.loading = self.any_image_loading;
            }

            {
                let vc = viewer_cache(cache, &options.source_id.unwrap_or(Id::NULL));
                *vc.scroll_to_id_target_mut() = self.deferred_scroll_to_heading.take();
            }

            if let Some(source_id) = split_points_id {
                if self.any_image_loading {
                    let vc = viewer_cache(cache, &source_id);
                    vc.split_points.clear();
                    vc.heading_y_positions.clear();
                } else {
                    let final_y = ui.next_widget_position().y;
                    viewer_cache(cache, &source_id).page_size =
                        Some(egui::vec2(max_width, final_y - content_origin_y));
                }
            } else {
                #[cfg(feature = "regex")]
                {
                    let viewport_top_y = ui.clip_rect().min.y - content_origin_y;
                    let viewport_height = ui.clip_rect().height();
                    let vc = viewer_cache(cache, &options.source_id.unwrap_or(Id::NULL));
                    vc.search_cache.update_show_viewport(
                        self.search_match_ys_scratch.drain(..),
                        viewport_top_y,
                        viewport_height,
                    );
                    vc.search_cache.last_viewport_top_y = viewport_top_y;
                }
            }
        });

        (re, std::mem::take(&mut self.checkbox_events))
    }

    fn full_render(
        &mut self,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions<'_>,
        text: &str,
        record_id: Option<Id>,
        max_width: f32,
        ui: &mut Ui,
    ) -> f32 {
        let mut events = pulldown_cmark::Parser::new_ext(
            text,
            parser_options_extras(options.math_fn.is_some(), options.enable_scroll_to_heading),
        )
        .into_offset_iter()
        .enumerate()
        .peekable();

        self.after_blank = lines_after_blank(text);
        let content_origin_y = ui.next_widget_position().y;
        self.content_origin_y = content_origin_y;
        self.content_origin_x = ui.max_rect().left();

        let mut block_start_position: Option<Pos2> = None;
        let mut block_start_src: Option<usize> = None;

        while let Some((index, (e, src_span))) = events.next() {
            let start_position = ui.next_widget_position();

            if let Some(layout) = self.block_layout.as_mut()
                && is_new_top_level(&src_span, self.top_level_end)
            {
                self.top_level_end = src_span.end;
                layout.blocks.push(BlockSpan {
                    src: src_span.clone(),
                    top: start_position.y - content_origin_y,
                });
            }

            let is_safe_block_start = !self.list.is_inside_a_list()
                && matches!(
                    e,
                    pulldown_cmark::Event::Start(
                        pulldown_cmark::Tag::Paragraph
                            | pulldown_cmark::Tag::Heading { .. }
                            | pulldown_cmark::Tag::CodeBlock(_)
                    )
                );
            if is_safe_block_start {
                block_start_position = Some(start_position);
                block_start_src = Some(src_span.start);
            }

            if let (
                Some(sid),
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { id: Some(id), .. }),
            ) = (record_id, &e)
            {
                viewer_cache(cache, &sid)
                    .heading_y_positions
                    .insert(id.to_string(), ui.cursor().min.y - content_origin_y);
            }

            let is_safe_block_end = !self.list.is_inside_a_list()
                && matches!(
                    e,
                    pulldown_cmark::Event::End(
                        pulldown_cmark::TagEnd::Paragraph
                            | pulldown_cmark::TagEnd::Heading { .. }
                            | pulldown_cmark::TagEnd::CodeBlock
                    )
                );

            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }

            let heading = matches!(
                e,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. })
            );
            let block_end_src = src_span.end;
            self.process_event(ui, &mut events, e, src_span, cache, options, max_width);
            if heading
                && let Some(block) = self
                    .block_layout
                    .as_mut()
                    .and_then(|layout| layout.blocks.last_mut())
            {
                block.top = ui.cursor().min.y - content_origin_y;
            }

            if let Some(source_id) = record_id
                && is_safe_block_end
            {
                let vc = viewer_cache(cache, &source_id);
                let end_position = ui.next_widget_position();

                let split_point_exists = vc.split_points.iter().any(|sp| sp.event_index == index);

                if !split_point_exists {
                    let raw_vstart = block_start_position.take().unwrap_or(start_position);
                    let vstart = egui::pos2(raw_vstart.x, raw_vstart.y - content_origin_y);
                    let vend = egui::pos2(end_position.x, end_position.y - content_origin_y);
                    let src_span = block_start_src.take().unwrap_or(block_end_src)..block_end_src;
                    vc.split_points.push(SplitPoint {
                        event_index: index,
                        vstart,
                        vend,
                        src_span,
                    });
                }
            }

            if index == 0 {
                self.line.should_not_start_newline_forced = false;
            }
        }
        content_origin_y
    }

    fn create_scroll_area(
        scroll_id: Id,
        scroll_options: &crate::CommonMarkScrollOptions,
    ) -> egui::ScrollArea {
        let mut scroll_area = egui::ScrollArea::new([scroll_options.horizontal_scrolling, true])
            .id_salt(scroll_id)
            .auto_shrink([false, true])
            .scroll_source(scroll_options.scroll_source)
            .wheel_scroll_multiplier(scroll_options.wheel_scroll_multiplier);

        if let Some(margin) = scroll_options.content_margin {
            scroll_area = scroll_area.content_margin(margin);
        }

        scroll_area
    }

    pub(crate) fn show_scrollable(
        &mut self,
        source_id: Id,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        scroll_options: &crate::CommonMarkScrollOptions,
        text: &str,
    ) {
        let available_size = ui.available_size();
        let scroll_id = source_id.with("_scroll_area");

        if !scroll_options.use_viewport_cache {
            let needs_rebuild = {
                let vc = viewer_cache(cache, &source_id);
                vc.page_size = None;
                vc.heading_y_positions.clear();
                let rebuild = vc.split_points.is_empty()
                    || (vc.available_size.x - available_size.x).abs() > 0.5;
                if rebuild {
                    vc.split_points.clear();
                    vc.available_size.x = available_size.x;
                }
                rebuild
            };

            Self::create_scroll_area(scroll_id, scroll_options).show(ui, |ui| {
                #[cfg(feature = "regex")]
                let viewport_top_y = ui.clip_rect().min.y - ui.next_widget_position().y;
                let vc = viewer_cache(cache, &source_id);
                apply_pending_scroll_delta(vc, ui);
                let sid = if needs_rebuild { Some(source_id) } else { None };

                self.show(ui, cache, options, text, sid);

                if needs_rebuild {
                    viewer_cache(cache, &source_id).page_size = None;
                }

                #[cfg(feature = "regex")]
                {
                    viewer_cache(cache, &source_id)
                        .search_cache
                        .last_viewport_top_y = viewport_top_y;
                }
            });
            return;
        }

        let page_size = viewer_cache(cache, &source_id).page_size;
        let Some(page_size) = page_size else {
            Self::create_scroll_area(scroll_id, scroll_options).show(ui, |ui| {
                apply_pending_scroll_delta(viewer_cache(cache, &source_id), ui);
                self.show(ui, cache, options, text, Some(source_id));
            });

            viewer_cache(cache, &source_id).available_size = available_size;
            return;
        };

        #[cfg(feature = "regex")]
        {
            self.want_scroll_to_active_match = viewer_cache(cache, &source_id)
                .search_cache
                .take_pending_scroll_to_active_match();
        }

        let events = pulldown_cmark::Parser::new_ext(
            text,
            parser_options_extras(options.math_fn.is_some(), options.enable_scroll_to_heading),
        )
        .into_offset_iter()
        .collect::<Vec<_>>();

        let num_rows = events.len();

        let pending_scroll_y: Option<f32> = {
            let vc = viewer_cache(cache, &source_id);
            let slug_owned = vc.scroll_to_id_target().map(ToOwned::to_owned);
            slug_owned.as_ref().and_then(|slug| {
                if let Some(&y) = vc.heading_y_positions.get(slug) {
                    vc.scroll_to_id_target_mut().take();
                    Some(y)
                } else {
                    None
                }
            })
        };
        let pending_delta = {
            let vc = viewer_cache(cache, &source_id);
            std::mem::replace(&mut vc.pending_scroll_delta, egui::Vec2::ZERO)
        };

        #[cfg(feature = "regex")]
        let pending_match_scroll_y: Option<f32> = if self.want_scroll_to_active_match {
            let vc = viewer_cache(cache, &source_id);
            let search_cache = &vc.search_cache;
            let precise_y = search_cache
                .active_match()
                .and_then(|i| search_cache.search_match_virtual_ys().get(i).copied())
                .filter(|&y| y > 0.0);
            if precise_y.is_some() {
                precise_y
            } else {
                search_cache
                    .active_search_range()
                    .map(|r| r.start)
                    .and_then(|start| {
                        search_cache.virtual_y_for_byte_offset(&vc.split_points, start)
                    })
            }
        } else {
            None
        };

        Self::create_scroll_area(scroll_id, scroll_options).show_viewport(ui, |ui, viewport| {
            if let Some(y) = pending_scroll_y {
                let r = egui::Rect::from_min_size(
                    egui::pos2(0.0, ui.next_widget_position().y + y),
                    egui::Vec2::ZERO,
                );
                ui.scroll_to_rect(r, Some(egui::Align::TOP));
            }

            #[cfg(feature = "regex")]
            Self::scroll_with_animation(ui, viewport, pending_match_scroll_y);

            if pending_delta != egui::Vec2::ZERO {
                ui.scroll_with_delta(pending_delta);
            }

            ui.set_height(page_size.y);
            let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);

            let max_width = options.max_width(ui);
            ui.allocate_ui_with_layout(egui::vec2(max_width, 0.0), layout, |ui| {
                reading_style(ui);

                let viewport_height = viewport.max.y - viewport.min.y;
                let render_below = viewport.max.y + viewport_height;
                let (skip_height, skip_count, take_count) = {
                    let vc = viewer_cache(cache, &source_id);
                    #[cfg(feature = "regex")]
                    {
                        let search_cache = &mut vc.search_cache;
                        search_cache.last_viewport_top_y = viewport.min.y;
                        search_cache.last_viewport_height = viewport_height;
                    }
                    let preceding_split = vc
                        .split_points
                        .iter()
                        .rfind(|sp| sp.vend.y < viewport.min.y);
                    let first_vend = preceding_split.map_or(Pos2::ZERO, |sp| sp.vend);
                    let last_event_index = vc
                        .split_points
                        .iter()
                        .find(|sp| sp.vstart.y > render_below)
                        .map_or(num_rows, |sp| sp.event_index);
                    let skip_height = first_vend.y.max(0.0);
                    let (skip_count, take_count) = if let Some(sp) = preceding_split {
                        self.line.should_not_start_newline_forced = false;
                        let take = last_event_index.saturating_sub(sp.event_index);
                        (sp.event_index + 1, take)
                    } else {
                        (0, last_event_index)
                    };
                    (skip_height, skip_count, take_count)
                };

                self.after_blank = lines_after_blank(text);
                self.content_origin_y = ui.clip_rect().min.y - viewport.min.y;
                self.content_origin_x = ui.max_rect().left();
                self.search_match_ys_scratch.clear();

                let mut events = events
                    .into_iter()
                    .enumerate()
                    .skip(skip_count)
                    .take(take_count)
                    .peekable();

                ui.push_id(("__cm_viewport", skip_count), |ui| {
                    ui.allocate_space(egui::vec2(max_width, skip_height));

                    if !ui.ctx().will_discard() {
                        while let Some((i, (e, src_span))) = events.next() {
                            if events.peek().is_none() {
                                self.line.should_end_newline_forced = false;
                            }
                            self.process_event(
                                ui,
                                &mut events,
                                e,
                                src_span,
                                cache,
                                options,
                                max_width,
                            );
                            if i == 0 {
                                self.line.should_not_start_newline_forced = false;
                            }
                        }

                        let vc = viewer_cache(cache, &source_id);
                        *vc.scroll_to_id_target_mut() = self.deferred_scroll_to_heading.take();

                        #[cfg(feature = "regex")]
                        vc.search_cache.update_show_viewport(
                            self.search_match_ys_scratch.drain(..),
                            viewport.min.y,
                            viewport_height,
                        );
                    }
                });
            });
        });

        if self.any_image_loading {
            let vc = viewer_cache(cache, &source_id);
            vc.page_size = None;
            vc.split_points.clear();
            vc.heading_y_positions.clear();
        }

        #[cfg(feature = "regex")]
        if self.want_scroll_to_active_match {
            let vc = viewer_cache(cache, &source_id);
            if vc.search_cache.retry_scroll_to_active_match() && vc.split_points.is_empty() {
                vc.page_size = None;
            }
        }

        {
            let vc = viewer_cache(cache, &source_id);
            let width_changed = (available_size.x - vc.available_size.x).abs() > 0.5;
            vc.available_size = available_size;
            if width_changed {
                vc.page_size = None;
                vc.split_points.clear();
                vc.heading_y_positions.clear();
            }
        }
    }

    #[cfg(feature = "regex")]
    fn scroll_with_animation(ui: &Ui, viewport: egui::Rect, pending_match_scroll_y: Option<f32>) {
        if let Some(y) = pending_match_scroll_y
            && (y < viewport.min.y || y > viewport.max.y)
        {
            let r = egui::Rect::from_min_size(
                egui::pos2(0.0, ui.next_widget_position().y + y),
                egui::Vec2::ZERO,
            );
            ui.scroll_to_rect_animation(
                r,
                Some(egui::Align::Center),
                egui::style::ScrollAnimation::none(),
            );
            ui.ctx().request_discard("scroll to active search match");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn process_event<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        self.event(ui, event, src_span, cache, options, max_width);

        self.def_list_def_wrapping(events, max_width, cache, options, ui);
        self.item_list_wrapping(events, max_width, cache, options, ui);
        self.table(events, cache, options, ui, max_width);
        self.blockquote(events, max_width, cache, options, ui);
    }

    fn def_list_def_wrapping<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        if self.def_list.is_def_list_def {
            self.def_list.is_def_list_def = false;

            let item_events = delayed_events(events, |tag| {
                matches!(tag, pulldown_cmark::TagEnd::DefinitionListDefinition)
            });

            let mut events_iter = item_events.into_iter().enumerate().peekable();

            self.line.try_insert_start(ui);

            self.line.should_start_newline = false;
            if let Some((_, (e, src_span))) = events_iter.next() {
                self.process_event(ui, &mut events_iter, e, src_span, cache, options, max_width);
            }

            spacer(ui, " ".repeat(options.indentation_spaces));
            self.line.should_start_newline = true;
            self.line.should_end_newline = false;
            ui.horizontal_wrapped(|ui| {
                while let Some((_, (e, src_span))) = events_iter.next() {
                    self.process_event(
                        ui,
                        &mut events_iter,
                        e,
                        src_span,
                        cache,
                        options,
                        max_width,
                    );
                }
            });
            self.line.should_end_newline = true;

            if !matches!(
                events.peek(),
                Some((
                    _,
                    (
                        pulldown_cmark::Event::End(pulldown_cmark::TagEnd::DefinitionList),
                        _
                    )
                ))
            ) {
                self.line.try_insert_end(ui);
            }
        }
    }

    fn item_list_wrapping<'e>(
        &mut self,
        events: &mut impl Iterator<Item = EventIteratorItem<'e>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        if self.is_list_item {
            self.is_list_item = false;

            let item_events = nested_events(
                events,
                |tag| matches!(tag, pulldown_cmark::Tag::Item),
                |tag| matches!(tag, pulldown_cmark::TagEnd::Item),
            );
            let task = item_events
                .iter()
                .find(|(event, _)| {
                    !matches!(
                        event,
                        pulldown_cmark::Event::Start(pulldown_cmark::Tag::Paragraph)
                    )
                })
                .is_some_and(|(event, _)| {
                    matches!(event, pulldown_cmark::Event::TaskListMarker(_))
                });
            self.marker = self.list.start_item(ui, task);
            self.row = Some(Row::Fresh);
            let mut events_iter = item_events.into_iter().enumerate().peekable();

            ui.horizontal_wrapped(|ui| {
                while let Some((_, (e, src_span))) = events_iter.next() {
                    self.process_event(
                        ui,
                        &mut events_iter,
                        e,
                        src_span,
                        cache,
                        options,
                        max_width,
                    );
                }
            });
        }
    }

    fn blockquote<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        if self.is_blockquote {
            self.is_blockquote = false;
            let mut collected_events = nested_events(
                events,
                |tag| matches!(tag, pulldown_cmark::Tag::BlockQuote(_)),
                |tag| matches!(tag, pulldown_cmark::TagEnd::BlockQuote(_)),
            );
            let parent = self.row.take().map(|_| {
                (
                    std::mem::take(&mut self.list),
                    self.line.should_start_newline,
                    self.line.should_end_newline,
                )
            });
            if parent.is_some() {
                self.line.should_start_newline = true;
                self.line.should_end_newline = true;
            } else {
                self.line.try_insert_start(ui);
            }

            self.line.should_not_start_newline_forced = false;

            #[cfg(feature = "regex")]
            let identifier_src_range: Range<usize> = collected_events
                .iter()
                .find(|(e, _)| matches!(e, pulldown_cmark::Event::Text(_)))
                .map(|(_, r)| r.clone())
                .unwrap_or(0..0);

            if let Some(alert) = parse_alerts(&options.alerts, &mut collected_events) {
                #[cfg(feature = "regex")]
                let ident_src = identifier_src_range;

                quote(ui, alert.accent_color, |ui| {
                    newline(ui);
                    ui.colored_label(alert.accent_color, alert.icon.to_string());
                    ui.add_space(3.0);

                    #[cfg(feature = "regex")]
                    let (has_title_match, is_title_active, title_global_idx) = {
                        let vc = viewer_cache(cache, &options.source_id.unwrap_or(Id::NULL));
                        let search_cache = &vc.search_cache;
                        let ranges = search_cache.search_ranges();
                        let has_match = !ranges.is_empty()
                            && ranges
                                .iter()
                                .any(|r| r.start < ident_src.end && r.end > ident_src.start);
                        let is_active = has_match
                            && search_cache.active_search_range().is_some_and(|a| {
                                a.start < ident_src.end && a.end > ident_src.start
                            });
                        let global_idx = if has_match {
                            ranges
                                .iter()
                                .enumerate()
                                .find(|(_, r)| r.start < ident_src.end && r.end > ident_src.start)
                                .map(|(i, _)| i)
                        } else {
                            None
                        };
                        (has_match, is_active, global_idx)
                    };

                    #[cfg(not(feature = "regex"))]
                    let (has_title_match, _is_title_active, _title_global_idx): (
                        bool,
                        bool,
                        Option<usize>,
                    ) = (false, false, None);

                    if has_title_match {
                        #[cfg(feature = "regex")]
                        {
                            let title_len = alert.identifier_rendered.len();
                            let intervals = vec![(0..title_len, is_title_active)];
                            let (_, active_rect, all_rects) = label_with_search_highlight(
                                ui,
                                RichText::new(&alert.identifier_rendered).color(alert.accent_color),
                                &intervals,
                                options.search_match_bg(ui),
                                options.search_active_match_bg(ui),
                            );
                            if let Some(idx) = title_global_idx
                                && let Some(Some(rect)) = all_rects.first()
                            {
                                self.search_match_ys_scratch
                                    .push((idx, rect.min.y - self.content_origin_y));
                            }
                            if self.want_scroll_to_active_match
                                && let Some(rect) = active_rect
                            {
                                ui.scroll_to_rect(rect, Some(egui::Align::Center));
                                self.want_scroll_to_active_match = false;
                            }
                        }
                    } else {
                        ui.colored_label(alert.accent_color, &alert.identifier_rendered);
                    }

                    newline(ui);
                    let mut events = collected_events.into_iter().enumerate().peekable();
                    while let Some((_, (event, src_span))) = events.next() {
                        self.process_event(
                            ui,
                            &mut events,
                            event,
                            src_span,
                            cache,
                            options,
                            max_width,
                        );
                    }
                });
            } else {
                collected_events.pop();
                quote(ui, ui.visuals().weak_text_color(), |ui| {
                    let previous_quote = self.text_style.quote;
                    self.text_style.quote = true;
                    let mut events = collected_events.into_iter().enumerate().peekable();
                    while let Some((index, (event, src_span))) = events.next() {
                        self.line.should_not_start_newline_forced = index == 0;
                        self.line.should_end_newline_forced = events.peek().is_some();
                        self.process_event(
                            ui,
                            &mut events,
                            event,
                            src_span,
                            cache,
                            options,
                            max_width,
                        );
                    }
                    self.line.should_not_start_newline_forced = false;
                    self.line.should_end_newline_forced = true;
                    self.text_style.quote = previous_quote;
                });
            }

            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }

            if let Some((list, start, end)) = parent {
                self.list = list;
                self.line.should_start_newline = start;
                self.line.should_end_newline = end;
                self.line.should_end_newline_forced = true;
                self.row = Some(Row::Closed);
            } else {
                self.line.try_insert_end(ui);
            }
            self.is_blockquote = false;
        }
    }

    fn run_count(&self) -> usize {
        self.block_layout.as_ref().map_or(0, |l| l.runs.len())
    }

    #[allow(clippy::cast_possible_truncation)]
    fn table<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
        max_width: f32,
    ) {
        if self.is_table {
            self.line.try_insert_start(ui);

            let id = ui.make_persistent_id(("_table", self.curr_table));
            self.curr_table += 1;

            #[cfg(feature = "regex")]
            let want_scroll_before = self.want_scroll_to_active_match;
            #[cfg(feature = "regex")]
            let scratch_start = self.search_match_ys_scratch.len();

            let row_gap = table_row_gap(ui);
            let frame = egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::symmetric(2, (row_gap / 2.0) as i8));
            let alignments = std::mem::take(&mut self.table_alignments);
            frame.show(ui, |ui| {
                let Table { header, rows } = parse_table(events);
                let cell_spans: Vec<_> = header
                    .iter()
                    .chain(rows.iter().flatten())
                    .filter_map(|col| {
                        col.iter().find_map(|(event, span)| {
                            matches!(
                                event,
                                pulldown_cmark::Event::Start(pulldown_cmark::Tag::TableCell)
                            )
                            .then_some(span.clone())
                        })
                    })
                    .collect();

                let shape_key = id.with("_shape");
                let known = ui
                    .data(|data| data.get_temp::<std::sync::Arc<TableShape>>(shape_key))
                    .unwrap_or_default();
                ui.spacing_mut().scroll.content_margin.bottom = if known.scrolls {
                    ui.spacing().scroll.bar_width as i8
                } else {
                    0
                };
                let min_column = ui.spacing().interact_size.x;
                let columns: Vec<f32> = (0..alignments.len())
                    .map(|col| {
                        let widths = known.widths.iter().filter_map(|row| row.get(col));
                        widths.copied().fold(min_column, f32::max)
                    })
                    .collect();
                let mut widths: Vec<Vec<f32>> = Vec::new();
                let indent = |row: usize, col: usize| {
                    let free = columns
                        .get(col)
                        .zip(known.widths.get(row).and_then(|row| row.get(col)))
                        .map_or(0.0, |(column, width)| (column - width).max(0.0));
                    match alignments.get(col) {
                        Some(pulldown_cmark::Alignment::Right) => free,
                        Some(pulldown_cmark::Alignment::Center) => free / 2.0,
                        _ => 0.0,
                    }
                };

                let stripes = ui.painter().add(egui::Shape::Noop);
                let mut row_rects: Vec<Vec<egui::Rect>> = Vec::new();
                let mut recorded = Vec::new();
                let mut grid_rect = egui::Rect::NOTHING;
                let scroll_key = id.with("_hscroll_to");
                let mut area = egui::ScrollArea::horizontal().id_salt(id.with("_hscroll"));
                if let Some(offset) = ui.data_mut(|data| data.remove_temp::<f32>(scroll_key)) {
                    area = area.horizontal_scroll_offset(offset);
                }
                let scroll = area.show(ui, |ui| {
                    let grid = egui::Grid::new(id).spacing([0.0, row_gap]);
                    let grid = grid.striped(false).show(ui, |ui| {
                        let mut cells = Vec::new();
                        let mut natural = Vec::new();
                        let header_strong = self.text_style.strong;
                        for (index, col) in header.into_iter().enumerate() {
                            let indent = indent(0, index);
                            let runs = self.run_count();
                            let cell = table_cell(ui, indent, |ui| {
                                for (e, src_span) in col {
                                    self.text_style.strong = true;
                                    let tmp_start = std::mem::replace(
                                        &mut self.line.should_start_newline,
                                        false,
                                    );
                                    let tmp_end =
                                        std::mem::replace(&mut self.line.should_end_newline, false);
                                    self.event(ui, e, src_span, cache, options, max_width);
                                    self.line.should_start_newline = tmp_start;
                                    self.line.should_end_newline = tmp_end;
                                }
                            });
                            natural.push(cell.response.rect.width() - indent);
                            cells.push(cell.response.rect);
                            recorded.push(self.run_count() > runs);
                        }
                        self.text_style.strong = header_strong;
                        row_rects.push(std::mem::take(&mut cells));
                        widths.push(std::mem::take(&mut natural));

                        ui.end_row();

                        for row in rows {
                            if row.is_empty() {
                                continue;
                            }
                            for (index, col) in row.into_iter().enumerate() {
                                let indent = indent(row_rects.len(), index);
                                let runs = self.run_count();
                                let cell = table_cell(ui, indent, |ui| {
                                    for (e, src_span) in col {
                                        let tmp_start = std::mem::replace(
                                            &mut self.line.should_start_newline,
                                            false,
                                        );
                                        let tmp_end = std::mem::replace(
                                            &mut self.line.should_end_newline,
                                            false,
                                        );
                                        self.event(ui, e, src_span, cache, options, max_width);
                                        self.line.should_start_newline = tmp_start;
                                        self.line.should_end_newline = tmp_end;
                                    }
                                });
                                natural.push(cell.response.rect.width() - indent);
                                cells.push(cell.response.rect);
                                recorded.push(self.run_count() > runs);
                            }
                            row_rects.push(std::mem::take(&mut cells));
                            widths.push(std::mem::take(&mut natural));

                            ui.end_row();
                        }
                    });

                    grid_rect = grid.response.rect;
                });

                let shape = TableShape {
                    scrolls: grid_rect.width() > scroll.inner_rect.width() + 0.5,
                    widths,
                };
                if shape.moves_cells(&known, &alignments) {
                    ui.ctx().request_discard("table shape changed");
                    ui.data_mut(|data| data.insert_temp(shape_key, std::sync::Arc::new(shape)));
                }

                if let Some(layout) = self.block_layout.as_mut() {
                    let rects = row_rects.iter().flat_map(|row| {
                        let bounds = row
                            .iter()
                            .copied()
                            .reduce(egui::Rect::union)
                            .unwrap_or(egui::Rect::NOTHING);
                        row.iter().enumerate().map(move |(col, rect)| {
                            egui::Rect::from_min_max(
                                egui::pos2(rect.left(), bounds.top()),
                                egui::pos2(
                                    row.get(col + 1).map_or(grid_rect.right(), egui::Rect::left),
                                    bounds.bottom(),
                                ),
                            )
                        })
                    });
                    for ((src, rect), recorded) in cell_spans.into_iter().zip(rects).zip(recorded) {
                        if !recorded {
                            layout.runs.push(TextRun {
                                src,
                                rect: rect.translate(-egui::vec2(
                                    self.content_origin_x,
                                    self.content_origin_y,
                                )),
                                code: false,
                                galley: None,
                                chunks: Vec::new(),
                            });
                        }
                    }
                }

                let frame_rect = ui.min_rect() + frame.inner_margin;
                paint_table_rules(
                    ui,
                    frame_rect,
                    scroll.inner_rect,
                    grid_rect,
                    &row_rects,
                    row_gap,
                    stripes,
                );
                let viewport = scroll.inner_rect;
                let max_offset = scroll.content_size.x - viewport.width();
                if max_offset > 0.5
                    && let Some(layout) = self.block_layout.as_mut()
                {
                    let bar_width = ui.spacing().scroll.bar_width;
                    let bottom = viewport.top() + scroll.content_size.y;
                    let bar = egui::Rect::from_min_max(
                        egui::pos2(viewport.left(), bottom - bar_width),
                        egui::pos2(viewport.right(), bottom + 2.0),
                    );
                    layout.table_scrolls.push(TableScroll {
                        bar: bar
                            .translate(-egui::vec2(self.content_origin_x, self.content_origin_y)),
                        key: scroll_key,
                        offset: scroll.state.clamped_offset().x,
                        max_offset,
                        ratio: scroll.content_size.x / viewport.width().max(1.0),
                    });
                }
            });

            #[cfg(feature = "regex")]
            if want_scroll_before
                && !self.want_scroll_to_active_match
                && let Some(active_idx) =
                    viewer_cache(cache, &options.source_id.unwrap_or(Id::NULL))
                        .search_cache
                        .active_match()
            {
                let match_virtual_y = self.search_match_ys_scratch[scratch_start..]
                    .iter()
                    .find(|(gi, _)| *gi == active_idx)
                    .map(|(_, y)| *y);
                if let Some(vy) = match_virtual_y {
                    let screen_y = self.content_origin_y + vy;
                    let line_height = ui.text_style_height(&TextStyle::Body);
                    let target_rect = egui::Rect::from_min_size(
                        egui::pos2(0.0, screen_y),
                        egui::vec2(1.0, line_height),
                    );
                    ui.scroll_to_rect(target_rect, Some(egui::Align::Center));
                }
            }

            self.is_table = false;
            if self.end_nested_block() {
                return;
            }
            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }

            self.line.try_insert_end(ui);
        }
    }

    fn event(
        &mut self,
        ui: &mut Ui,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if !matches!(
            event,
            pulldown_cmark::Event::Start(_)
                | pulldown_cmark::Event::End(_)
                | pulldown_cmark::Event::Rule
        ) && self.code_block.is_none()
            && !self.is_table
        {
            self.continue_row(ui);
        }
        match event {
            pulldown_cmark::Event::Start(tag) => {
                self.start_tag(ui, tag, src_span.start, cache, options);
            }
            pulldown_cmark::Event::End(tag) => self.end_tag(ui, tag, cache, options, max_width),
            pulldown_cmark::Event::Text(text) => {
                self.event_text(text, src_span, ui, cache, options);
            }
            pulldown_cmark::Event::Code(text) => {
                self.text_style.code = true;
                if self.link.is_none() && self.image.is_none() {
                    let rich = rich_text(&self.text_style, self.bold_family.as_ref(), ui, &text);
                    keep_on_row(ui, rich, line_metrics(&self.text_style, ui).1);
                }
                self.event_text(text, src_span, ui, cache, options);
                self.text_style.code = false;
            }
            pulldown_cmark::Event::InlineHtml(text) => {
                self.event_text(text, src_span, ui, cache, options);
            }

            pulldown_cmark::Event::Html(text) => {
                if options.html_fn.is_some() {
                    self.html_block.push_str(&text);
                } else {
                    self.event_text(text, src_span, ui, cache, options);
                }
            }
            pulldown_cmark::Event::FootnoteReference(footnote) => {
                footnote_start(ui, &footnote);
            }
            pulldown_cmark::Event::SoftBreak => {
                if self.link.is_some() || self.image.is_some() {
                    self.event_text(" ".into(), src_span, ui, cache, options);
                } else {
                    soft_break(ui);
                }
            }
            pulldown_cmark::Event::HardBreak => {
                if self.image.is_some() {
                    self.event_text(" ".into(), src_span, ui, cache, options);
                } else if self.link.is_some() {
                    self.event_text("\n".into(), src_span, ui, cache, options);
                } else {
                    newline(ui);
                }
            }
            pulldown_cmark::Event::Rule => {
                self.start_nested_block(ui, src_span.start);
                self.line.try_insert_start(ui);
                centred_rule(ui);
                self.end_nested_block();
                self.line.try_insert_end(ui);
            }
            pulldown_cmark::Event::TaskListMarker(mut checkbox) => {
                let icon = ui.spacing().icon_width;
                let slot = egui::Rect::from_center_size(
                    self.marker.center(),
                    egui::vec2(icon, self.marker.height()),
                );
                let mut slot_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(slot)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                slot_ui.spacing_mut().interact_size.y = icon;
                if options.mutable {
                    if slot_ui
                        .add(egui::Checkbox::without_text(&mut checkbox))
                        .clicked()
                    {
                        self.checkbox_events.push(CheckboxClickEvent {
                            checked: checkbox,
                            span: src_span,
                        });
                    }
                } else {
                    slot_ui.add(ImmutableCheckbox::without_text(&mut checkbox));
                }
            }
            pulldown_cmark::Event::InlineMath(tex) => {
                if let Some(math_fn) = options.math_fn {
                    math_fn(ui, &tex, true);
                }
            }
            pulldown_cmark::Event::DisplayMath(tex) => {
                if let Some(math_fn) = options.math_fn {
                    math_fn(ui, &tex, false);
                }
            }
        }
    }

    fn event_text(
        &mut self,
        text: CowStr,
        src_span: Range<usize>,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) {
        if let Some(image) = &mut self.image {
            image.push_alt_text(
                rich_text(&self.text_style, self.bold_family.as_ref(), ui, &text),
                src_span,
            );
        } else if let Some(block) = &mut self.code_block {
            block.push_text(&text, src_span);
        } else if let Some(link) = &mut self.link {
            link.push_text(
                rich_text(&self.text_style, self.bold_family.as_ref(), ui, &text),
                src_span,
            );
        } else {
            let predicted = self
                .block_layout
                .is_some()
                .then(|| {
                    predict_label_galley(
                        ui,
                        rich_text(&self.text_style, self.bold_family.as_ref(), ui, &text),
                    )
                })
                .flatten();
            let from = (self.block_layout.is_some() && predicted.is_none()).then(|| next_shape(ui));
            let shown = from.map(|_| text.to_string());
            let length = text.len();
            let rect = self.event_label(text, src_span.clone(), ui, cache, options);
            let predicted = predicted.or_else(|| {
                from.zip(shown.as_deref())
                    .and_then(|(from, shown)| painted_galley(ui, from, shown))
            });
            let origin = egui::vec2(self.content_origin_x, self.content_origin_y);
            if let Some(layout) = self.block_layout.as_mut() {
                layout.runs.push(TextRun {
                    src: src_span.clone(),
                    rect: rect.translate(-origin),
                    code: false,
                    galley: predicted.map(|(pos, galley)| (pos.to_vec2() - origin, galley)),
                    chunks: vec![(0..length, src_span)],
                });
            }
        }
    }

    #[cfg(not(feature = "regex"))]
    #[allow(unused_variables)]
    fn event_label(
        &self,
        text: CowStr,
        src_span: Range<usize>,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) -> egui::Rect {
        let rich_text = rich_text(&self.text_style, self.bold_family.as_ref(), ui, &text);
        label(ui, rich_text, false).rect
    }

    #[cfg(feature = "regex")]
    fn event_label(
        &mut self,
        text: CowStr,
        src_span: Range<usize>,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) -> egui::Rect {
        let rich_text = rich_text(&self.text_style, self.bold_family.as_ref(), ui, &text);

        let vc = viewer_cache(cache, &options.source_id.unwrap_or(Id::NULL));
        let search_cache = &mut vc.search_cache;
        let ranges = search_cache.search_ranges();
        if ranges.is_empty() {
            return label(ui, rich_text, false).rect;
        }

        let intervals = search_intervals(
            ranges,
            search_cache.active_search_range(),
            &src_span,
            text.len(),
        );
        let (label, active_rect, all_rects) = label_with_search_highlight(
            ui,
            rich_text,
            &intervals,
            options.search_match_bg(ui),
            options.search_active_match_bg(ui),
        );

        let content_origin_y = self.content_origin_y;
        let global_match_indices: Vec<usize> = search_cache
            .search_ranges()
            .iter()
            .enumerate()
            .filter(|(_, r)| r.start < r.end && r.start < src_span.end && r.end > src_span.start)
            .map(|(i, _)| i)
            .collect();

        for (global_idx, maybe_rect) in global_match_indices.iter().zip(all_rects.iter()) {
            if let Some(rect) = maybe_rect {
                self.search_match_ys_scratch
                    .push((*global_idx, rect.min.y - content_origin_y));
            }
        }

        if self.want_scroll_to_active_match
            && let Some(rect) = active_rect
        {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
            self.want_scroll_to_active_match = false;
        }
        label.rect
    }

    fn start_tag(
        &mut self,
        ui: &mut Ui,
        tag: pulldown_cmark::Tag,
        at: usize,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) {
        let nested = matches!(
            tag,
            pulldown_cmark::Tag::Paragraph
                | pulldown_cmark::Tag::Heading { .. }
                | pulldown_cmark::Tag::BlockQuote(_)
                | pulldown_cmark::Tag::CodeBlock(_)
                | pulldown_cmark::Tag::Item
                | pulldown_cmark::Tag::Table(_)
                | pulldown_cmark::Tag::HtmlBlock
        ) && self.start_nested_block(ui, at);
        let vc = viewer_cache(cache, &options.source_id.unwrap_or(Id::NULL));
        match tag {
            pulldown_cmark::Tag::Paragraph => {
                self.line.try_insert_start(ui);
            }
            pulldown_cmark::Tag::Heading { level, id, .. } => {
                if let Some(scroll_target) = vc.scroll_to_id_target()
                    && let Some(id) = id
                    && id.into_string() == scroll_target
                {
                    ui.scroll_to_cursor(Some(egui::Align::TOP));
                    vc.scroll_to_id_target_mut().take();
                }

                if !nested && !self.line.should_not_start_newline_forced {
                    let body = TextStyle::Body.resolve(ui.style()).size;
                    let gap = egui::RichText::new("\n").line_height(Some(body * 0.75));
                    spacer(ui, gap.clone());
                    spacer(ui, gap);
                }
                self.text_style.heading = Some(match level {
                    HeadingLevel::H1 => 0,
                    HeadingLevel::H2 => 1,
                    HeadingLevel::H3 => 2,
                    HeadingLevel::H4 => 3,
                    HeadingLevel::H5 => 4,
                    HeadingLevel::H6 => 5,
                });
            }

            pulldown_cmark::Tag::BlockQuote(_) => {
                self.is_blockquote = true;
            }
            pulldown_cmark::Tag::CodeBlock(c) => {
                match c {
                    pulldown_cmark::CodeBlockKind::Fenced(lang) => {
                        self.code_block = Some(crate::CodeBlock {
                            lang: Some(lang.to_string()),
                            content: "".to_string(),
                            chunks: Vec::new(),
                        });
                    }
                    pulldown_cmark::CodeBlockKind::Indented => {
                        self.code_block = Some(crate::CodeBlock {
                            lang: None,
                            content: "".to_string(),
                            chunks: Vec::new(),
                        });
                    }
                }
                if !nested && !self.line.should_not_start_newline_forced {
                    newline(ui);
                }
            }

            pulldown_cmark::Tag::List(point) => {
                let outermost = self.row.is_none();
                if outermost {
                    self.line.try_insert_start(ui);
                    self.row = Some(Row::Fresh);
                    self.line.should_start_newline = false;
                    self.line.should_end_newline = false;
                }
                self.list.start_level(point, outermost);
            }

            pulldown_cmark::Tag::Item => {
                self.is_list_item = true;
            }

            pulldown_cmark::Tag::FootnoteDefinition(note) => {
                self.line.try_insert_start(ui);

                self.line.should_start_newline = false;
                self.line.should_end_newline = false;
                self.row = Some(Row::Fresh);
                footnote(ui, &note);
            }
            pulldown_cmark::Tag::Table(alignments) => {
                self.is_table = true;
                self.table_alignments = alignments;
            }
            pulldown_cmark::Tag::TableHead => {}
            pulldown_cmark::Tag::TableRow => {}
            pulldown_cmark::Tag::TableCell => {}
            pulldown_cmark::Tag::Emphasis => {
                self.inline_depth.emphasis += 1;
                self.text_style.emphasis = true;
            }
            pulldown_cmark::Tag::Strong => {
                self.inline_depth.strong += 1;
                self.text_style.strong = true;
            }
            pulldown_cmark::Tag::Strikethrough => {
                self.inline_depth.strikethrough += 1;
                self.text_style.strikethrough = true;
            }
            pulldown_cmark::Tag::Link { dest_url, .. } => {
                self.link = Some(crate::Link {
                    destination: dest_url.to_string(),
                    ..Default::default()
                });
            }
            pulldown_cmark::Tag::Image { dest_url, .. } => {
                self.image = Some(crate::Image::new(&dest_url, options));
            }
            pulldown_cmark::Tag::HtmlBlock => {
                self.line.try_insert_start(ui);
            }
            pulldown_cmark::Tag::MetadataBlock(_) => {}

            pulldown_cmark::Tag::DefinitionList => {
                self.line.try_insert_start(ui);
                self.def_list.is_first_item = true;
            }
            pulldown_cmark::Tag::DefinitionListTitle => {
                if !self.def_list.is_first_item {
                    self.line.try_insert_start(ui)
                } else {
                    self.def_list.is_first_item = false;
                }
            }
            pulldown_cmark::Tag::DefinitionListDefinition => {
                self.def_list.is_def_list_def = true;
            }
            pulldown_cmark::Tag::Superscript | pulldown_cmark::Tag::Subscript => {}
        }
    }

    fn end_tag(
        &mut self,
        ui: &mut Ui,
        tag: pulldown_cmark::TagEnd,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        match tag {
            pulldown_cmark::TagEnd::Paragraph => {
                self.end_nested_block();
                self.line.try_insert_end(ui);
            }
            pulldown_cmark::TagEnd::Heading { .. } => {
                self.end_nested_block();
                self.line.try_insert_end(ui);
                self.text_style.heading = None;
            }
            pulldown_cmark::TagEnd::BlockQuote(_) => {}
            pulldown_cmark::TagEnd::CodeBlock => {
                self.end_code_block(ui, cache, options, max_width);
            }

            pulldown_cmark::TagEnd::List(_) => {
                if self.list.end_level() {
                    self.row = None;
                    self.line.should_start_newline = true;
                    self.line.should_end_newline = true;
                    self.line.try_insert_end(ui);
                }
            }
            pulldown_cmark::TagEnd::Item => {
                self.end_nested_block();
            }
            pulldown_cmark::TagEnd::FootnoteDefinition => {
                self.row = None;
                self.line.should_start_newline = true;
                self.line.should_end_newline = true;
                self.line.try_insert_end(ui);
            }
            pulldown_cmark::TagEnd::Table => {}
            pulldown_cmark::TagEnd::TableHead => {}
            pulldown_cmark::TagEnd::TableRow => {}
            pulldown_cmark::TagEnd::TableCell => {}
            pulldown_cmark::TagEnd::Emphasis => {
                self.inline_depth.emphasis = self.inline_depth.emphasis.saturating_sub(1);
                self.text_style.emphasis = self.inline_depth.emphasis > 0;
            }
            pulldown_cmark::TagEnd::Strong => {
                self.inline_depth.strong = self.inline_depth.strong.saturating_sub(1);
                self.text_style.strong = self.inline_depth.strong > 0;
            }
            pulldown_cmark::TagEnd::Strikethrough => {
                self.inline_depth.strikethrough = self.inline_depth.strikethrough.saturating_sub(1);
                self.text_style.strikethrough = self.inline_depth.strikethrough > 0;
            }
            pulldown_cmark::TagEnd::Link => {
                if let Some(link) = self.link.take() {
                    let destination = link.destination.clone();
                    let chunks = link.chunks.clone();
                    let shown: String = link.text.iter().map(|text| text.text()).collect();
                    let from = self.block_layout.is_some().then(|| next_shape(ui));
                    let before = ui.cursor().min;
                    let row = ui.text_style_height(&TextStyle::Body);
                    self.show_link(ui, cache, options, link);
                    if let Some(layout) = self.block_layout.as_mut() {
                        let after = ui.cursor().min;
                        let left = self.content_origin_x;
                        let rect = if (after.y - before.y).abs() < 0.5 {
                            egui::Rect::from_min_max(before, egui::pos2(after.x, before.y + row))
                        } else {
                            egui::Rect::from_min_max(
                                egui::pos2(left, before.y),
                                egui::pos2(left + max_width, after.y + row),
                            )
                        };
                        let origin = egui::vec2(self.content_origin_x, self.content_origin_y);
                        let galley = from
                            .and_then(|from| painted_galley(ui, from, &shown))
                            .map(|(pos, galley)| (pos.to_vec2() - origin, galley));
                        let rects = galley.as_ref().map_or_else(
                            || vec![rect.translate(-origin)],
                            |(offset, galley)| {
                                galley
                                    .rows
                                    .iter()
                                    .map(|row| row.rect_without_leading_space().translate(*offset))
                                    .collect()
                            },
                        );
                        if let Some(src) = chunks
                            .first()
                            .zip(chunks.last())
                            .map(|(first, last)| first.1.start..last.1.end)
                        {
                            layout.runs.push(TextRun {
                                src,
                                rect: rect.translate(-origin),
                                code: false,
                                galley,
                                chunks,
                            });
                        }
                        layout.links.push(LinkRun { rects, destination });
                    }
                }
            }
            pulldown_cmark::TagEnd::Image => {
                if let Some(image) = self.image.take() {
                    let container = if self.is_table {
                        usize::MAX
                    } else {
                        ui.max_rect().width() as usize
                    };
                    let narrowed = CommonMarkOptions {
                        max_image_width: options.max_image_width.map(|width| width.min(container)),
                        default_width: options.default_width,
                        show_alt_text_on_hover: options.show_alt_text_on_hover,
                        source_id: options.source_id,
                        #[cfg(feature = "regex")]
                        search_match_bg: options.search_match_bg,
                        #[cfg(feature = "regex")]
                        search_active_match_bg: options.search_active_match_bg,
                        ..Default::default()
                    };
                    let (height, scrolled, match_ys) = image.end(
                        ui,
                        cache,
                        &narrowed,
                        self.want_scroll_to_active_match,
                        self.content_origin_y,
                    );
                    if height < 1.0 {
                        self.any_image_loading = true;
                    }
                    if scrolled {
                        self.want_scroll_to_active_match = false;
                    }
                    self.search_match_ys_scratch.extend(match_ys);
                }
            }
            pulldown_cmark::TagEnd::HtmlBlock => {
                if let Some(html_fn) = options.html_fn {
                    html_fn(ui, &self.html_block);
                    self.html_block.clear();
                }
                self.end_nested_block();
            }

            pulldown_cmark::TagEnd::MetadataBlock(_) => {}

            pulldown_cmark::TagEnd::DefinitionList => self.line.try_insert_end(ui),
            pulldown_cmark::TagEnd::DefinitionListTitle
            | pulldown_cmark::TagEnd::DefinitionListDefinition => {}
            pulldown_cmark::TagEnd::Superscript | pulldown_cmark::TagEnd::Subscript => {}
        }
    }

    fn show_link(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        link: crate::Link,
    ) {
        let crate::Link {
            destination,
            text,
            chunks,
        } = link;
        if text.is_empty() {
            return;
        }
        let line = line_metrics(&self.text_style, ui).1;
        let mut job = egui::text::LayoutJob::default();
        for text in text {
            text.append_to(
                &mut job,
                ui.style(),
                egui::FontSelection::Default,
                ui.text_valign(),
            );
        }
        if job
            .sections
            .iter()
            .any(|section| section.format.line_height != Some(line))
        {
            keep_on_row(ui, job.clone(), line);
        }
        #[cfg(feature = "regex")]
        let (intervals, ranges) = {
            let search = cache.search_cache_mut(&options.source_id.unwrap_or(Id::NULL));
            (
                chunked_search_intervals(
                    &chunks,
                    search.search_ranges(),
                    search.active_search_range(),
                ),
                search.search_ranges().to_vec(),
            )
        };
        #[cfg(feature = "regex")]
        if !intervals.is_empty() {
            apply_search_highlights(
                &mut job,
                &intervals,
                options.search_match_bg(ui),
                options.search_active_match_bg(ui),
            );
        }
        let response = if cache.link_hooks().contains_key(&destination) {
            let response = label(ui, job, true);
            if response.clicked() || response.middle_clicked() {
                cache.link_hooks_mut().insert(destination, true);
            }
            response
        } else if options.enable_scroll_to_heading
            && let Some(slug) = destination.strip_prefix('#')
        {
            let response = label(ui, job, true);
            if response.clicked() {
                self.deferred_scroll_to_heading = Some(slug.to_owned());
            }
            response
        } else {
            let response = label(ui, job, true);
            if response.clicked_with_open_in_background() || response.clicked() {
                ui.open_url(egui::OpenUrl {
                    url: destination.clone(),
                    new_tab: response.clicked_with_open_in_background(),
                });
            }
            if ui.style().url_in_tooltip {
                response.on_hover_text(destination)
            } else {
                response
            }
        };
        #[cfg(feature = "regex")]
        {
            if self.want_scroll_to_active_match && intervals.iter().any(|(_, active)| *active) {
                ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
                self.want_scroll_to_active_match = false;
            }
            let y = response.rect.min.y - self.content_origin_y;
            let start = chunks.iter().map(|(_, src)| src.start).min();
            let end = chunks.iter().map(|(_, src)| src.end).max();
            self.search_match_ys_scratch.extend(
                ranges
                    .iter()
                    .enumerate()
                    .filter(|(_, range)| Some(range.start) < end && Some(range.end) > start)
                    .map(|(index, _)| (index, y)),
            );
        }
        #[cfg(not(feature = "regex"))]
        let _ = (response, chunks);
    }

    fn end_code_block(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if let Some(block) = self.code_block.take() {
            let src = block
                .chunks
                .first()
                .zip(block.chunks.last())
                .map(|(first, last)| first.1.start..last.1.end);
            let chunks = block.chunks.clone();
            let shown = block
                .content
                .strip_suffix('\n')
                .unwrap_or(&block.content)
                .to_owned();
            let bleed = if ui.max_rect().left() > self.content_origin_x {
                0.0
            } else {
                code_inset(ui).x
            };
            let frame = egui::Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(ui.style().noninteractive().corner_radius)
                .inner_margin(code_padding(ui))
                .outer_margin(egui::Margin::symmetric(-bleed as i8, 0));
            let width = max_width - frame.total_margin().sum().x;
            let egui::InnerResponse {
                inner: (from, (scrolled, match_ys)),
                response,
            } = frame.show(ui, |ui| {
                ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
                let code = TextStyle::Monospace.resolve(ui.style());
                ui.style_mut().text_styles.insert(TextStyle::Body, code);
                ui.spacing_mut().interact_size.y = 0.0;
                (
                    next_shape(ui),
                    block.end(
                        ui,
                        cache,
                        options,
                        width,
                        self.want_scroll_to_active_match,
                        self.content_origin_y,
                    ),
                )
            });
            draw_copy_icon(ui, from);
            if let Some(index) = painted_rect(ui, from) {
                ui.painter()
                    .set(egui::layers::ShapeIdx(index), egui::Shape::Noop);
            }
            #[cfg(feature = "regex")]
            if scrolled {
                self.want_scroll_to_active_match = false;
            }
            #[cfg(feature = "regex")]
            self.search_match_ys_scratch.extend(match_ys);
            #[cfg(not(feature = "regex"))]
            let _ = (scrolled, match_ys);
            let origin = egui::vec2(self.content_origin_x, self.content_origin_y);
            if let (Some(layout), Some(src)) = (self.block_layout.as_mut(), src) {
                let rect = response.rect.expand2(egui::vec2(bleed, 0.0));
                let galley = painted_galley(ui, from, &shown)
                    .map(|(pos, galley)| (pos.to_vec2() - origin, galley));
                layout.runs.push(TextRun {
                    src,
                    rect: rect.translate(-origin),
                    code: true,
                    galley,
                    chunks,
                });
            }
            if !self.end_nested_block() && self.line.should_end_newline_forced {
                newline(ui);
            }
        }
    }
}

pub const BODY_LINE_SCALE: f32 = 1.5;
pub const HEADING_SCALES: [f32; 6] = [2.0, 1.7, 1.45, 1.25, 1.12, 1.0];
pub const HEADING_LINE_SCALE: f32 = 1.25;
pub const QUOTE_BAR_INSET: f32 = 5.0;
pub const QUOTE_BAR_WIDTH: f32 = 3.0;

pub fn quote_indent(ui: &Ui) -> f32 {
    TextStyle::Body.resolve(ui.style()).size.round()
}

fn quote(ui: &mut Ui, accent: egui::Color32, add_contents: impl FnOnce(&mut Ui)) {
    let bar = ui.painter().add(egui::Shape::Noop);
    let margin = egui::Margin {
        left: quote_indent(ui) as i8,
        ..Default::default()
    };
    let rect = egui::Frame::new()
        .outer_margin(margin)
        .show(ui, add_contents)
        .response
        .rect;
    let bar_shape = egui::Shape::line_segment(
        [
            rect.left_top() + egui::vec2(0.0, QUOTE_BAR_INSET),
            rect.left_bottom() - egui::vec2(0.0, QUOTE_BAR_INSET),
        ],
        egui::Stroke::new(QUOTE_BAR_WIDTH, accent),
    );
    ui.painter().set(bar, bar_shape);
}

fn centred_rule(ui: &mut Ui) {
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(rect.x_range(), rect.center().y, stroke);
}

#[derive(Clone, Debug, Default)]
struct TableShape {
    widths: Vec<Vec<f32>>,
    scrolls: bool,
}

impl TableShape {
    fn moves_cells(&self, known: &Self, alignments: &[pulldown_cmark::Alignment]) -> bool {
        use pulldown_cmark::Alignment::{Center, Right};

        let changed = |col: usize| {
            self.widths.len() != known.widths.len()
                || self.widths.iter().zip(&known.widths).any(|(a, b)| {
                    let width = |row: &Vec<f32>| row.get(col).copied().unwrap_or_default();
                    (width(a) - width(b)).abs() > 0.25
                })
        };
        self.scrolls != known.scrolls
            || alignments
                .iter()
                .enumerate()
                .any(|(col, alignment)| matches!(alignment, Right | Center) && changed(col))
    }
}

pub fn table_row_gap(ui: &Ui) -> f32 {
    (TextStyle::Body.resolve(ui.style()).size / 4.0).round() * 2.0
}

fn table_cell(
    ui: &mut Ui,
    indent: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> egui::InnerResponse<()> {
    let size = egui::vec2(
        ui.available_size_before_wrap().x,
        ui.spacing().interact_size.y,
    );
    let layout = egui::Layout::left_to_right(egui::Align::BOTTOM);
    let padding = TextStyle::Body.resolve(ui.style()).size / 2.0;
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.add_space(padding + indent);
        add_contents(ui);
        ui.add_space(padding);
    })
}

pub fn body_row_height(ui: &Ui) -> f32 {
    let line = TextStyle::Body.resolve(ui.style()).size * BODY_LINE_SCALE;
    line.round_to_pixels(ui.pixels_per_point())
}

fn reading_style(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.spacing_mut().interact_size.y = body_row_height(ui);
    ui.style_mut().override_text_valign = Some(egui::Align::BOTTOM);
}

fn rich_text(
    style: &Style,
    bold: Option<&egui::FontFamily>,
    ui: &Ui,
    text: &str,
) -> egui::RichText {
    let mut rich = style.to_richtext(ui, text);
    let (size, mut line) = line_metrics(style, ui);
    if style.heading.is_some() {
        rich = rich.size(size);
    }
    if style.heading.is_some() || style.strong {
        rich = rich.strong().color(ui.visuals().strong_text_color());
        if !style.code
            && let Some(family) = bold
        {
            rich = rich.family(family.clone());
        }
    }
    if style.code {
        let body = egui::FontId::new(size, TextStyle::Body.resolve(ui.style()).family);
        let mut code = TextStyle::Monospace.resolve(ui.style());
        if style.heading.is_some() {
            code.size = size;
        }
        line = code_line_height(ui, body, code, line);
    }
    rich.line_height(Some(line))
}

fn keep_on_row(ui: &mut Ui, text: impl Into<egui::WidgetText>, line: f32) {
    let width = text
        .into()
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::FontSelection::Default,
        )
        .size()
        .x;
    if width > ui.available_size_before_wrap().x && width <= ui.available_width() {
        spacer(ui, egui::RichText::new("\n").line_height(Some(line)));
    }
    ui.allocate_exact_size(egui::vec2(0.0, line), egui::Sense::hover());
}

fn draw_copy_icon(ui: &Ui, from: usize) {
    let found = ui.ctx().graphics(|graphics| {
        graphics
            .get(ui.layer_id())?
            .all_entries()
            .enumerate()
            .skip(from)
            .filter_map(|(index, clipped)| match &clipped.shape {
                egui::Shape::Text(text) if matches!(text.galley.text(), "🗐" | "✔") => Some((
                    index,
                    text.galley.text() == "✔",
                    text.visual_bounding_rect().center(),
                    text.override_text_color.unwrap_or(text.fallback_color),
                )),
                _ => None,
            })
            .last()
    });
    let Some((index, copied, center, color)) = found else {
        return;
    };
    let size = TextStyle::Body.resolve(ui.style()).size;
    let stroke = egui::Stroke::new((size / 14.0).max(1.0), color);
    let at = |x: f32, y: f32| center + egui::vec2(x, y) * size;
    let shape = if copied {
        egui::Shape::line(vec![at(-0.3, 0.0), at(-0.08, 0.22), at(0.3, -0.24)], stroke)
    } else {
        let front = egui::Rect::from_two_pos(at(-0.12, -0.14), at(0.3, 0.36));
        egui::Shape::Vec(vec![
            egui::Shape::line(
                vec![
                    at(-0.12, 0.18),
                    at(-0.3, 0.18),
                    at(-0.3, -0.32),
                    at(0.12, -0.32),
                    at(0.12, -0.14),
                ],
                stroke,
            ),
            egui::Shape::rect_stroke(front, 1.0, stroke, egui::StrokeKind::Middle),
        ])
    };
    ui.painter().set(egui::layers::ShapeIdx(index), shape);
}

fn painted_rect(ui: &Ui, from: usize) -> Option<usize> {
    ui.ctx().graphics(|graphics| {
        graphics
            .get(ui.layer_id())?
            .all_entries()
            .skip(from)
            .position(|clipped| matches!(clipped.shape, egui::Shape::Rect(_)))
            .map(|offset| from + offset)
    })
}

fn line_metrics(style: &Style, ui: &Ui) -> (f32, f32) {
    let body = TextStyle::Body.resolve(ui.style()).size;
    match style.heading {
        Some(level) => {
            let size = body * HEADING_SCALES[usize::from(level)];
            (size, size * HEADING_LINE_SCALE)
        }
        None => (body, body * BODY_LINE_SCALE),
    }
}

fn code_padding(ui: &Ui) -> f32 {
    (TextStyle::Body.resolve(ui.style()).size / 2.0).round()
}

pub fn code_inset(ui: &Ui) -> egui::Vec2 {
    let frame = code_padding(ui) + ui.visuals().widgets.noninteractive.bg_stroke.width;
    egui::Vec2::splat(frame) + ui.spacing().button_padding
}

pub fn code_line_height(ui: &Ui, body: egui::FontId, code: egui::FontId, line: f32) -> f32 {
    let center = |font| {
        let galley = ui.fonts_mut(|fonts| {
            fonts.layout_no_wrap("x".to_owned(), font, egui::Color32::PLACEHOLDER)
        });
        galley
            .rows
            .first()
            .and_then(|row| row.glyphs.first())
            .map_or(0.0, |glyph| {
                glyph.font_face_ascent - glyph.font_face_height / 2.0
            })
    };
    (line + 2.0 * (center(code) - center(body))).max(0.0)
}

fn apply_pending_scroll_delta(vc: &mut ViewerCache, ui: &Ui) {
    let delta = std::mem::replace(&mut vc.pending_scroll_delta, egui::Vec2::ZERO);
    if delta != egui::Vec2::ZERO {
        ui.scroll_with_delta(delta);
    }
}

#[cfg(all(test, feature = "regex"))]
mod perf_tests {
    use egui::Id;

    use super::*;
    use crate::{CommonMarkCache, CommonMarkScrollOptions, CommonMarkViewer};

    fn full_render_count_for(id: Id) -> usize {
        *FULL_RENDER_COUNTS.lock().unwrap().get(&id).unwrap_or(&0)
    }

    fn big_document() -> String {
        let mut text = String::new();
        for i in 1..=1024_usize {
            text += &format!(
                "\n## Section {i}\n\nThis is section {i}.\n\n```rs\nvec.push({i});\n```\n\n"
            );
        }
        text
    }

    fn windowed_input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        }
    }

    fn show(ctx: &egui::Context, id: Id, cache: &mut CommonMarkCache, doc: &str) {
        ctx.run_ui(windowed_input(), |ui| {
            ui.set_min_height(600.0);
            CommonMarkViewer::new().show_scrollable(
                id,
                ui,
                cache,
                &CommonMarkScrollOptions::default().viewport_cache(true),
                doc,
            );
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn clicking_next_on_visible_match_does_not_force_full_render() {
        let source_id_str = "perf_test_next_click";
        let source_id = Id::unique(source_id_str);
        let doc = big_document();
        let ranges: Vec<std::ops::Range<usize>> = [1, 2, 3]
            .iter()
            .map(|i| {
                let query = format!("This is section {i}.");
                let pos = doc.find(&query).expect("expected to find section text");
                pos..pos + query.len()
            })
            .collect();
        let mut cache = CommonMarkCache::default();
        let search_cache = cache.search_cache_mut(&source_id);
        search_cache.set_search_ranges(ranges.clone());
        search_cache.set_active_search_range(ranges.first().cloned());

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::default());

        show(&ctx, source_id, &mut cache, &doc);

        let before = full_render_count_for(source_id);
        for i in 0..12 {
            let active = &ranges[i % ranges.len()];
            let search_cache = cache.search_cache_mut(&source_id);
            search_cache.set_active_search_range(Some(active.clone()));
            search_cache.scroll_to_active_search_match();

            show(&ctx, source_id, &mut cache, &doc);
        }

        assert_eq!(
            full_render_count_for(source_id) - before,
            0,
            "clicking Next/Previous on an on-screen match must not force a full re-render"
        );
    }

    #[test]
    fn jumping_to_offscreen_match_does_not_force_full_render() {
        let source_id_str = "offscreen_match";
        let source_id = Id::unique(source_id_str);
        let doc = big_document();
        let query = "This is section 1000.";
        let pos = doc.find(query).expect("expected to find section text");
        let target = pos..pos + query.len();

        let mut cache = CommonMarkCache::default();
        let search_cache = cache.search_cache_mut(&source_id);
        search_cache.set_search_ranges(vec![target.clone()]);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::default());

        let viewer_id = Id::unique("perf_test_offscreen_jump");

        show(&ctx, viewer_id, &mut cache, &doc);

        let search_cache = cache.search_cache_mut(&source_id);
        search_cache.set_active_search_range(Some(target));
        search_cache.scroll_to_active_search_match();

        let before = full_render_count_for(viewer_id);
        for _ in 0..10 {
            show(&ctx, viewer_id, &mut cache, &doc);
        }
        let delta = full_render_count_for(viewer_id) - before;

        assert_eq!(
            delta, 0,
            "jumping to an off-screen match must not force a full re-render"
        );
    }

    #[test]
    fn steady_state_search_does_not_force_full_render_every_frame() {
        let source_id_str = "steady_state_search";
        let source_id = Id::unique(source_id_str);
        let doc = big_document();
        let query = "push(123)";
        let ranges: Vec<_> = doc
            .match_indices(query)
            .map(|(start, found)| start..start + found.len())
            .collect();
        assert!(
            !ranges.is_empty(),
            "test setup: expected at least one match"
        );

        let mut cache = CommonMarkCache::default();
        let search_cache = cache.search_cache_mut(&source_id);
        search_cache.set_search_ranges(ranges.clone());
        search_cache.set_active_search_range(ranges.first().cloned());

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let viewer_id = Id::unique("perf_test_doc");
        let before = full_render_count_for(viewer_id);
        const FRAMES: usize = 5;
        for _ in 0..FRAMES {
            show(&ctx, viewer_id, &mut cache, &doc);
        }

        let delta = full_render_count_for(viewer_id) - before;
        assert!(
            delta <= 1,
            "expected at most 1 full render across {FRAMES} steady-state frames, got {delta}"
        );
    }
}

fn paint_table_rules(
    ui: &Ui,
    frame_rect: egui::Rect,
    viewport: egui::Rect,
    grid_rect: egui::Rect,
    row_rects: &[Vec<egui::Rect>],
    row_gap: f32,
    stripes: egui::layers::ShapeIdx,
) {
    if row_rects.is_empty() || grid_rect == egui::Rect::NOTHING {
        return;
    }
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    let min_row_height = ui.spacing().interact_size.y;
    let rows_painter = ui.painter().with_clip_rect(frame_rect);
    let columns_painter =
        ui.painter()
            .with_clip_rect(frame_rect.intersect(egui::Rect::from_x_y_ranges(
                viewport.x_range(),
                frame_rect.y_range(),
            )));

    let mut fills = Vec::new();
    let mut top = grid_rect.top();
    for (index, row) in row_rects.iter().enumerate() {
        let height = row
            .iter()
            .map(|r| r.height())
            .fold(min_row_height, f32::max);
        if index > 0 {
            rows_painter.hline(frame_rect.x_range(), top - row_gap / 2.0, stroke);
        }
        if index % 2 == 1 {
            let stripe = egui::Rect::from_x_y_ranges(
                frame_rect.x_range(),
                top - row_gap / 2.0..=top + height + row_gap / 2.0,
            );
            fills.push(egui::Shape::rect_filled(
                stripe,
                0.0,
                ui.visuals().faint_bg_color,
            ));
        }
        top += height + row_gap;
    }
    ui.painter().set(stripes, egui::Shape::Vec(fills));

    let columns = row_rects.iter().map(Vec::len).max().unwrap_or(0);
    for col in 1..columns {
        let left = row_rects
            .iter()
            .filter_map(|row| row.get(col))
            .map(|r| r.left())
            .fold(f32::MAX, f32::min);
        if left < f32::MAX {
            columns_painter.vline(left, frame_rect.y_range(), stroke);
        }
    }
}
