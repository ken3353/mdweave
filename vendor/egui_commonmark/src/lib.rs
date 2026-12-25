#![cfg_attr(feature = "document-features", doc = "# Features")]
#![cfg_attr(feature = "document-features", doc = document_features::document_features!())]

mod parsers;

pub use egui_commonmark_backend::RenderHtmlFn;
pub use egui_commonmark_backend::RenderMathFn;
pub use egui_commonmark_backend::alerts::{Alert, AlertBundle};
pub use egui_commonmark_backend::misc::CommonMarkCache;
#[cfg(feature = "regex")]
pub use egui_commonmark_backend::misc::SearchOptions;
pub use egui_commonmark_backend::pulldown::parser_options;

#[cfg(feature = "better_syntax_highlighting")]
pub use egui_commonmark_backend::syntect;

#[cfg(feature = "macros")]
pub use egui_commonmark_macros::*;

#[cfg(feature = "macros")]
#[doc(hidden)]
pub use egui_commonmark_backend;
pub use parsers::pulldown::{
    BODY_LINE_SCALE, BlockLayout, BlockSpan, HEADING_LINE_SCALE, HEADING_SCALES, LinkRun,
    QUOTE_BAR_INSET, QUOTE_BAR_WIDTH, TableScroll, TextRun, body_row_height, code_inset,
    code_line_height, paint_fills, quote_indent, table_row_gap, take_fills, top_level_blocks,
};

use egui_commonmark_backend::*;

#[derive(Debug, PartialEq)]
pub struct CommonMarkScrollOptions {
    scroll_source: egui::scroll_area::ScrollSource,
    wheel_scroll_multiplier: egui::Vec2,
    content_margin: Option<egui::Margin>,
    horizontal_scrolling: bool,
    pub use_viewport_cache: bool,
}

impl Default for CommonMarkScrollOptions {
    fn default() -> Self {
        Self {
            scroll_source: egui::scroll_area::ScrollSource::default(),
            wheel_scroll_multiplier: egui::Vec2::splat(1.0),
            content_margin: None,
            horizontal_scrolling: false,
            use_viewport_cache: false,
        }
    }
}

impl CommonMarkScrollOptions {
    pub fn viewport_cache(mut self, enable: bool) -> Self {
        self.use_viewport_cache = enable;
        self
    }

    pub fn horizontal_scrolling(mut self, enable: bool) -> Self {
        self.horizontal_scrolling = enable;
        self
    }

    #[inline]
    pub fn content_margin(mut self, margin: impl Into<egui::Margin>) -> Self {
        self.content_margin = Some(margin.into());
        self
    }

    #[inline]
    pub fn wheel_scroll_multiplier(mut self, multiplier: egui::Vec2) -> Self {
        self.wheel_scroll_multiplier = multiplier;
        self
    }

    #[inline]
    pub fn scroll_source(mut self, scroll_source: egui::scroll_area::ScrollSource) -> Self {
        self.scroll_source = scroll_source;
        self
    }
}

#[derive(Debug, Default)]
pub struct CommonMarkViewer<'f> {
    options: CommonMarkOptions<'f>,
    bold_family: Option<egui::FontFamily>,
}

impl<'f> CommonMarkViewer<'f> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bold_family(mut self, family: Option<egui::FontFamily>) -> Self {
        self.bold_family = family;
        self
    }

    pub fn indentation_spaces(mut self, spaces: usize) -> Self {
        self.options.indentation_spaces = spaces;
        self
    }

    pub fn max_image_width(mut self, width: Option<usize>) -> Self {
        self.options.max_image_width = width;
        self
    }

    pub fn default_width(mut self, width: Option<usize>) -> Self {
        self.options.default_width = width;
        self
    }

    pub fn show_alt_text_on_hover(mut self, show: bool) -> Self {
        self.options.show_alt_text_on_hover = show;
        self
    }

    pub fn default_implicit_uri_scheme<S: Into<String>>(mut self, scheme: S) -> Self {
        self.options.default_implicit_uri_scheme = scheme.into();
        self
    }

    pub fn explicit_image_uri_scheme(mut self, use_explicit: bool) -> Self {
        self.options.use_explicit_uri_scheme = use_explicit;
        self
    }

    #[cfg(feature = "better_syntax_highlighting")]
    pub fn syntax_theme_light<S: Into<String>>(mut self, theme: S) -> Self {
        self.options.theme_light = theme.into();
        self
    }

    #[cfg(feature = "better_syntax_highlighting")]
    pub fn syntax_theme_dark<S: Into<String>>(mut self, theme: S) -> Self {
        self.options.theme_dark = theme.into();
        self
    }

    pub fn alerts(mut self, alerts: AlertBundle) -> Self {
        self.options.alerts = alerts;
        self
    }

    pub fn render_math_fn(mut self, func: Option<&'f RenderMathFn>) -> Self {
        self.options.math_fn = func;
        self
    }

    pub fn render_html_fn(mut self, func: Option<&'f RenderHtmlFn>) -> Self {
        self.options.html_fn = func;
        self
    }

    pub fn enable_scroll_to_heading(mut self, enable: bool) -> Self {
        self.options.enable_scroll_to_heading = enable;
        self
    }

    #[cfg(feature = "regex")]
    pub fn search_match_color(mut self, color: egui::Color32) -> Self {
        self.options.search_match_bg = Some(color);
        self
    }

    #[cfg(feature = "regex")]
    pub fn search_active_match_color(mut self, color: egui::Color32) -> Self {
        self.options.search_active_match_bg = Some(color);
        self
    }

    pub fn show(
        self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        text: &str,
    ) -> egui::InnerResponse<()> {
        egui_commonmark_backend::prepare_show(cache, ui.ctx());

        let (response, _) = parsers::pulldown::CommonMarkViewerInternal::new(self.bold_family)
            .show(ui, cache, &self.options, text, None);

        response
    }

    pub fn show_blocks(
        self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        text: &str,
    ) -> (egui::InnerResponse<()>, BlockLayout) {
        egui_commonmark_backend::prepare_show(cache, ui.ctx());

        let mut viewer = parsers::pulldown::CommonMarkViewerInternal::new(self.bold_family);
        viewer.record_blocks();
        let (response, _) = viewer.show(ui, cache, &self.options, text, None);
        (response, viewer.take_block_layout())
    }

    pub fn show_with_id(
        mut self,
        id: egui::Id,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        text: &str,
    ) -> egui::InnerResponse<()> {
        self.options.source_id = Some(id);
        self.show(ui, cache, text)
    }

    pub fn show_mut(
        mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        text: &mut String,
    ) -> egui::InnerResponse<()> {
        self.options.mutable = true;
        egui_commonmark_backend::prepare_show(cache, ui.ctx());

        let (mut inner_response, checkmark_events) =
            parsers::pulldown::CommonMarkViewerInternal::new(self.bold_family).show(
                ui,
                cache,
                &self.options,
                text,
                None,
            );

        for ev in checkmark_events {
            if ev.checked {
                text.replace_range(ev.span, "[x]")
            } else {
                text.replace_range(ev.span, "[ ]")
            }

            inner_response.response.mark_changed();
        }

        inner_response
    }

    pub fn show_scrollable(
        mut self,
        id: egui::Id,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        scroll_options: &CommonMarkScrollOptions,
        text: &str,
    ) {
        self.options.source_id = Some(id);
        egui_commonmark_backend::prepare_show(cache, ui.ctx());
        parsers::pulldown::CommonMarkViewerInternal::new(self.bold_family).show_scrollable(
            id,
            ui,
            cache,
            &self.options,
            scroll_options,
            text,
        );
    }
}

pub(crate) fn newline(ui: &mut egui::Ui) {
    let line = egui::TextStyle::Body.resolve(ui.style()).size * BODY_LINE_SCALE;
    spacer(ui, egui::RichText::new("\n").line_height(Some(line)));
}

pub(crate) fn spacer(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).selectable(false));
}

pub const LIST_GAP: f32 = 4.0;

pub fn list_marker_width(ui: &egui::Ui, number: Option<u64>) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, ' ')) * 4.0;
    let Some(number) = number else {
        return width;
    };
    let overhang = font.size * 0.75;
    let label = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(format!("{number}."), font, egui::Color32::PLACEHOLDER)
            .size()
            .x
    });
    width.max(label - overhang)
}

pub fn checkbox_width(ui: &egui::Ui) -> f32 {
    ui.spacing().icon_width + LIST_GAP
}

pub fn list_indent(ui: &egui::Ui, nested: bool, number: Option<u64>, task: bool) -> f32 {
    slot_indent(
        ui,
        list_marker_width(ui, number),
        nested,
        number.is_some() && task,
    )
}

fn slot_indent(ui: &egui::Ui, slot: f32, nested: bool, numbered_task: bool) -> f32 {
    let gap = if nested { 0.0 } else { LIST_GAP };
    let checkbox = if numbered_task {
        checkbox_width(ui)
    } else {
        0.0
    };
    slot + gap + checkbox
}

pub(crate) struct ListLevel {
    current_number: Option<u64>,
    outermost: bool,
}

#[derive(Default)]
pub(crate) struct List {
    items: Vec<ListLevel>,
}

impl List {
    pub fn start_level(&mut self, first_number: Option<u64>, outermost: bool) {
        self.items.push(ListLevel {
            current_number: first_number,
            outermost,
        });
    }

    pub fn is_inside_a_list(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn start_item(&mut self, ui: &mut egui::Ui, task: bool) -> egui::Rect {
        let nested = self.items.len() > 1;
        let number = self.items.last().and_then(|item| item.current_number);
        let slot = list_marker_width(ui, number);
        let font = egui::TextStyle::Body.resolve(ui.style());
        let color = ui.visuals().strong_text_color();
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(
                slot_indent(ui, slot, nested, number.is_some() && task),
                body_row_height(ui),
            ),
            egui::Sense::hover(),
        );
        let beside = |right: f32, width: f32| {
            egui::Rect::from_x_y_ranges(right - LIST_GAP - width..=right - LIST_GAP, rect.y_range())
        };
        let mut slot = beside(rect.right(), slot);
        if let Some(number) = number {
            let checkbox = beside(rect.right(), ui.spacing().icon_width);
            if task {
                slot = slot.translate(egui::vec2(-checkbox_width(ui), 0.0));
            }
            ui.painter().text(
                slot.right_center(),
                egui::Align2::RIGHT_CENTER,
                format!("{number}."),
                font,
                color,
            );
            if let Some(item) = self.items.last_mut() {
                item.current_number = Some(number.saturating_add(1));
            }
            if task {
                return checkbox;
            }
        } else if !task {
            let radius = ui.fonts_mut(|fonts| fonts.row_height(&font)) / 6.0;
            if nested {
                ui.painter()
                    .circle_stroke(slot.center(), radius, (0.6, color));
            } else {
                ui.painter().circle_filled(slot.center(), radius, color);
            }
        }
        slot
    }

    pub fn end_level(&mut self) -> bool {
        self.items.pop().is_some_and(|level| level.outermost)
    }
}
