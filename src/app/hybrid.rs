use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use egui::text::{CCursor, LayoutJob, LayoutSection};
use egui::text_edit::TextEditOutput;
use egui::{Color32, FontFamily, Stroke, TextFormat};
use egui_commonmark::syntect::easy::HighlightLines;
use egui_commonmark::syntect::highlighting::ThemeSet;
use egui_commonmark::syntect::parsing::SyntaxSet;
use egui_commonmark::syntect::util::LinesWithEndings;
use egui_commonmark::{
    BODY_LINE_SCALE, HEADING_LINE_SCALE, HEADING_SCALES, QUOTE_BAR_INSET, QUOTE_BAR_WIDTH,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::editing::char_to_byte;
use super::hybrid_lines::{item_number, Line, Outline};
use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Heading(u8),
    Bold,
    Italic,
    Code,
    Strike,
    Link,
    Quote,
    QuoteMarker,
    ListMarker(Option<u64>, usize),
    TaskMarker(bool),
    Rule,
    Syntax,
    SetextUnderline,
    Fence(bool),
    Boxed,
    Padded,
    CodeBlock(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    range: Range<usize>,
    kind: Kind,
}

struct CodeState {
    language: String,
    closing: Option<Range<usize>>,
}

fn starts_line(source: &str, at: usize) -> bool {
    source[..at].chars().next_back().is_none_or(|c| c == '\n')
}

fn add(spans: &mut Vec<Span>, range: Range<usize>, kind: Kind) {
    if !range.is_empty() {
        spans.push(Span { range, kind });
    }
}

fn delimit(spans: &mut Vec<Span>, range: &Range<usize>, width: usize) {
    add(spans, range.start..range.start + width, Kind::Syntax);
    add(spans, range.end - width..range.end, Kind::Syntax);
}

#[expect(clippy::too_many_lines)]
fn classify(source: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut links: Vec<(Range<usize>, Option<Range<usize>>)> = Vec::new();
    let mut code: Option<CodeState> = None;
    let mut lists = Vec::new();
    let mut items = Vec::new();
    for (event, range) in
        Parser::new_ext(source, egui_commonmark::parser_options()).into_offset_iter()
    {
        if !matches!(event, Event::End(TagEnd::Link)) {
            for (_, label) in &mut links {
                *label = Some(label.as_ref().map_or_else(
                    || range.clone(),
                    |r| r.start.min(range.start)..r.end.max(range.end),
                ));
            }
        }
        match event {
            Event::Start(tag) => match tag {
                Tag::Strong | Tag::Emphasis | Tag::Strikethrough => {
                    emphasis(source, &range, &tag, &mut spans);
                }
                Tag::Heading { level, .. } => heading(source, range, level as u8, &mut spans),
                Tag::Link { .. } => {
                    add(&mut spans, range.clone(), Kind::Link);
                    links.push((range, None));
                }
                Tag::BlockQuote(_) => quote(source, range, &mut spans),
                Tag::List(number) => lists.push(number),
                Tag::Item => {
                    let number = item_number(&mut lists);
                    items.push(list_marker(
                        source,
                        range.start,
                        number,
                        lists.len(),
                        &mut spans,
                    ));
                }
                Tag::CodeBlock(kind) => {
                    code = Some(start_code(source, range, kind, &mut spans));
                }
                _ => {}
            },
            Event::End(TagEnd::Link) => {
                if let Some((link, label)) = links.pop() {
                    if let Some(label) = label {
                        add(&mut spans, link.start..label.start, Kind::Syntax);
                        add(&mut spans, label.end..link.end, Kind::Syntax);
                    } else {
                        add(&mut spans, link, Kind::Syntax);
                    }
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(closing) = code.take().and_then(|c| c.closing) {
                    let line_end = source[closing.end..]
                        .find('\n')
                        .filter(|_| !source[..closing.end].ends_with('\n'))
                        .map_or(closing.end, |offset| closing.end + offset + 1);
                    let empty = !source[range.start..closing.start].trim_end().contains('\n');
                    if let Some(opening) = spans
                        .iter_mut()
                        .rev()
                        .find(|span| span.kind == Kind::Fence(false))
                        .filter(|_| empty)
                    {
                        opening.kind = Kind::Fence(true);
                    }
                    add(&mut spans, closing.start..line_end, Kind::Fence(empty));
                }
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::End(TagEnd::Item) => {
                items.pop();
            }
            Event::TaskListMarker(checked) => {
                if let Some(Some(marker)) = items.last() {
                    for span in &mut spans {
                        if span.range == *marker && matches!(span.kind, Kind::ListMarker(None, _)) {
                            span.kind = Kind::Syntax;
                        }
                    }
                }
                add(&mut spans, range.clone(), Kind::TaskMarker(checked));
                add(&mut spans, range, Kind::Syntax);
            }
            Event::Text(_) if code.is_some() => {
                if let Some(code) = &mut code {
                    if let Some(closing) = &mut code.closing {
                        closing.start = closing.start.max(range.end);
                    }
                    add(&mut spans, range, Kind::CodeBlock(code.language.clone()));
                }
            }
            Event::Code(_) => {
                let width = source[range.clone()]
                    .bytes()
                    .take_while(|b| *b == b'`')
                    .count();
                add(&mut spans, range.clone(), Kind::Code);
                delimit(&mut spans, &range, width);
            }
            Event::Rule => {
                let end = range.start + source[range.clone()].trim_end_matches(['\r', '\n']).len();
                add(&mut spans, range.start..end, Kind::Rule);
                add(&mut spans, range.start..end, Kind::Syntax);
            }
            _ => {}
        }
    }

    let code_ranges: Vec<_> = spans
        .iter()
        .filter(|s| matches!(s.kind, Kind::CodeBlock(_)))
        .map(|s| s.range.clone())
        .collect();
    spans.retain(|s| {
        if !matches!(s.kind, Kind::QuoteMarker | Kind::Syntax) {
            return true;
        }
        let index = code_ranges.partition_point(|range| range.end <= s.range.start);
        !code_ranges
            .get(index)
            .is_some_and(|range| range.contains(&s.range.start))
    });
    spans.sort_unstable_by_key(|s| (s.range.start, s.range.end));
    spans.dedup();
    spans
}

fn emphasis(source: &str, range: &Range<usize>, tag: &Tag<'_>, spans: &mut Vec<Span>) {
    let (kind, width) = match tag {
        Tag::Strong => (Kind::Bold, 2),
        Tag::Emphasis => (Kind::Italic, 1),
        _ => (
            Kind::Strike,
            if source[range.clone()].starts_with("~~") {
                2
            } else {
                1
            },
        ),
    };
    add(spans, range.clone(), kind);
    delimit(spans, range, width);
}

fn start_code(
    source: &str,
    range: Range<usize>,
    kind: CodeBlockKind<'_>,
    spans: &mut Vec<Span>,
) -> CodeState {
    let line = source[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let indented =
        matches!(kind, CodeBlockKind::Indented) && source[line..range.start].trim().is_empty();
    add(
        spans,
        if indented { line } else { range.start }..range.end,
        Kind::Code,
    );
    match kind {
        CodeBlockKind::Fenced(info) => {
            let opening = range.start + source[range.clone()].find('\n').unwrap_or(range.len());
            let body = opening + usize::from(opening < range.end);
            let prefixed = source[line..range.start]
                .chars()
                .all(|c| c == '>' || c.is_whitespace());
            add(spans, range.clone(), Kind::Boxed);
            add(
                spans,
                if prefixed { line } else { range.start }..body,
                Kind::Fence(false),
            );
            CodeState {
                language: info.split_whitespace().next().unwrap_or("txt").to_owned(),
                closing: Some(body..range.end),
            }
        }
        CodeBlockKind::Indented => {
            if indented {
                add(spans, line..range.end, Kind::Boxed);
                add(spans, line..range.end, Kind::Padded);
            }
            CodeState {
                language: "txt".to_owned(),
                closing: None,
            }
        }
    }
}

fn heading(source: &str, range: Range<usize>, level: u8, spans: &mut Vec<Span>) {
    let text = &source[range.clone()];
    let hashes = text.bytes().take_while(|b| *b == b'#').count();
    if hashes == 0 {
        if let Some((start, _)) = text.trim_end().rsplit_once('\n') {
            let underline_start = range.start + start.len() + 1;
            add(spans, range.start..underline_start, Kind::Heading(level));
            add(spans, underline_start..range.end, Kind::SetextUnderline);
        }
        return;
    }
    add(spans, range.clone(), Kind::Heading(level));
    let prefix = hashes
        + text[hashes..]
            .bytes()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
    add(spans, range.start..range.start + prefix, Kind::Syntax);
    let trimmed = text.trim_end();
    let closing = trimmed.bytes().rev().take_while(|b| *b == b'#').count();
    let start = trimmed.len() - closing;
    if closing > 0 && start > hashes && trimmed.as_bytes()[start - 1].is_ascii_whitespace() {
        add(
            spans,
            range.start + start..range.start + trimmed.len(),
            Kind::Syntax,
        );
    }
}

fn list_marker(
    source: &str,
    start: usize,
    number: Option<u64>,
    depth: usize,
    spans: &mut Vec<Span>,
) -> Option<Range<usize>> {
    let text = &source[start..];
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let width = if digits > 0 && matches!(text.as_bytes().get(digits), Some(b'.' | b')')) {
        digits + 1
    } else if matches!(text.as_bytes().first(), Some(b'-' | b'*' | b'+')) {
        1
    } else {
        return None;
    };
    add(spans, start..start + width, Kind::ListMarker(number, depth));
    add(spans, start..start + width, Kind::Syntax);
    Some(start..start + width)
}

fn quote(source: &str, range: Range<usize>, spans: &mut Vec<Span>) {
    add(spans, range.clone(), Kind::Quote);
    let mut start = range.start;
    for line in source[range].split_inclusive('\n') {
        let mut trimmed = line.trim_start_matches([' ', '\t']);
        while trimmed.starts_with('>') {
            let marker = start + line.len() - trimmed.len();
            add(spans, marker..marker + 1, Kind::Syntax);
            add(spans, marker..marker + 1, Kind::QuoteMarker);
            trimmed = trimmed[1..].trim_start_matches([' ', '\t']);
        }
        start += line.len();
    }
}

pub(super) fn reveal_lines(source: &str, selection: Range<usize>) -> Range<usize> {
    let a = char_to_byte(source, selection.start.min(selection.end));
    let b = char_to_byte(source, selection.start.max(selection.end));
    let start = source[..a].rfind('\n').map_or(0, |p| p + 1);
    let end = source[b..].find('\n').map_or(source.len(), |p| b + p + 1);
    start..end
}

#[derive(Default)]
struct Highlighter {
    sets: Option<(SyntaxSet, ThemeSet)>,
}

impl egui::cache::ComputerMut<(&str, &str, &str), Vec<(Range<usize>, Color32)>> for Highlighter {
    fn compute(
        &mut self,
        (theme, language, code): (&str, &str, &str),
    ) -> Vec<(Range<usize>, Color32)> {
        let (syntaxes, themes) = self.sets.get_or_insert_with(|| {
            (
                SyntaxSet::load_defaults_newlines(),
                ThemeSet::load_defaults(),
            )
        });
        let syntax = syntaxes
            .find_syntax_by_token(language)
            .unwrap_or_else(|| syntaxes.find_syntax_plain_text());
        let mut lines = HighlightLines::new(syntax, &themes.themes[theme]);
        let mut tokens = Vec::new();
        let mut start = 0;
        for line in LinesWithEndings::from(code) {
            for (style, piece) in lines.highlight_line(line, syntaxes).unwrap_or_default() {
                let color = style.foreground;
                tokens.push((
                    start..start + piece.len(),
                    Color32::from_rgb(color.r, color.g, color.b),
                ));
                start += piece.len();
            }
        }
        tokens
    }
}

pub(super) fn section_piece(section: &LayoutSection, range: Range<usize>) -> LayoutSection {
    let mut piece = section.clone();
    if range.start != section.byte_range.start.0 {
        piece.leading_space = 0.0;
    }
    piece.byte_range = range.start.into()..range.end.into();
    piece
}

pub(super) fn row_rect(output: &TextEditOutput, byte: usize) -> egui::Rect {
    let chars = output.galley.job.text[..byte].chars().count();
    output
        .galley
        .pos_from_cursor(CCursor::new(chars))
        .translate(output.galley_pos.to_vec2())
}

type Highlights = egui::cache::FrameCache<Vec<(Range<usize>, Color32)>, Highlighter>;

struct Formats {
    base: TextFormat,
    code: egui::FontId,
    code_line: f32,
    code_inset: egui::Vec2,
    code_row: f32,
    heading_code_lines: [f32; 6],
    bold: Option<FontFamily>,
    accent: Color32,
    muted: Color32,
    strong: Color32,
    code_bg: Color32,
    code_block_bg: Color32,
}

impl Formats {
    fn new(ui: &egui::Ui, palette: Palette) -> Self {
        let strong = ui.visuals().strong_text_color();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let size = font.size;
        let code = egui::TextStyle::Monospace.resolve(ui.style());
        let code_line = |size: f32, code_size: f32, line: f32| {
            egui_commonmark::code_line_height(
                ui,
                egui::FontId::new(size, font.family.clone()),
                egui::FontId::new(code_size, code.family.clone()),
                line,
            )
        };
        Self {
            code_line: code_line(size, code.size, size * BODY_LINE_SCALE),
            code_inset: egui_commonmark::code_inset(ui),
            code_row: ui.fonts_mut(|fonts| fonts.row_height(&code)),
            heading_code_lines: HEADING_SCALES.map(|scale| {
                code_line(
                    size * scale,
                    size * scale,
                    size * scale * HEADING_LINE_SCALE,
                )
            }),
            base: TextFormat {
                font_id: font,
                color: palette.editor_fg,
                line_height: Some(size * BODY_LINE_SCALE),
                ..TextFormat::default()
            },
            code,
            bold: crate::fonts::bold_family(ui),
            accent: ui.visuals().hyperlink_color,
            muted: ui.visuals().weak_text_color(),
            strong,
            code_bg: ui.visuals().code_bg_color,
            code_block_bg: ui.visuals().extreme_bg_color,
        }
    }

    fn span<'a>(&self, kinds: impl Iterator<Item = &'a Kind>, hidden: bool) -> TextFormat {
        let mut format = self.base.clone();
        let mut bold = false;
        let mut code = false;
        let mut code_block = false;
        let mut link = false;
        let mut syntax = false;
        let mut hidden_line = None;
        let mut fence = false;
        let mut boxed = false;
        let mut heading = None;
        for kind in kinds {
            match kind {
                Kind::Heading(level) => {
                    let level = usize::from(level - 1);
                    heading = Some(level);
                    format.font_id.size *= HEADING_SCALES[level];
                    format.line_height = Some(format.font_id.size * HEADING_LINE_SCALE);
                    bold = true;
                }
                Kind::Bold => bold = true,
                Kind::Italic => format.italics = true,
                Kind::Code => code = true,
                Kind::CodeBlock(_) => {
                    code = true;
                    code_block = true;
                }
                Kind::Strike => format.strikethrough = Stroke::new(1.0, self.muted),
                Kind::Link => link = true,
                Kind::Quote => format.color = self.muted,
                Kind::Syntax => syntax = true,
                Kind::SetextUnderline => {
                    syntax = true;
                    hidden_line = Some(0.1);
                }
                Kind::Fence(empty) => {
                    syntax = true;
                    fence = true;
                    hidden_line = Some(if *empty {
                        self.code_inset.y * 2.0
                    } else {
                        self.code_inset.y
                    });
                }
                Kind::Boxed => boxed = true,
                Kind::ListMarker(..)
                | Kind::TaskMarker(_)
                | Kind::QuoteMarker
                | Kind::Rule
                | Kind::Padded => {}
            }
        }
        if bold {
            if let Some(family) = &self.bold {
                format.font_id.family = family.clone();
            }
            format.color = self.strong;
        }
        if code {
            format.font_id.family = self.code.family.clone();
            if heading.is_none() {
                format.font_id.size = self.code.size;
            }
            format.line_height = (!code_block && !fence)
                .then(|| heading.map_or(self.code_line, |level| self.heading_code_lines[level]));
            if !boxed {
                format.background = if code_block {
                    self.code_block_bg
                } else {
                    self.code_bg
                };
            }
        }
        if link {
            format.color = self.accent;
            format.underline = Stroke::new(1.0, self.muted);
        }
        if syntax {
            format.color = if hidden {
                Color32::TRANSPARENT
            } else {
                self.muted
            };
            if hidden {
                format.font_id.size = 0.1;
                format.line_height = hidden_line.or(format.line_height);
            }
            format.background = Color32::TRANSPARENT;
            format.underline = Stroke::NONE;
            format.strikethrough = Stroke::NONE;
        }
        format
    }
}

fn padded_rows(source: &str, spans: &[Span]) -> Vec<Option<(usize, usize)>> {
    spans
        .iter()
        .map(|span| {
            (span.kind == Kind::Padded).then(|| {
                let text = &source[span.range.clone()];
                (
                    span.range.start + text.find('\n').unwrap_or(text.len()),
                    span.range.start + text.trim_end().rfind('\n').map_or(0, |at| at + 1),
                )
            })
        })
        .collect()
}

fn leads(
    ui: &egui::Ui,
    source: &str,
    formats: &Formats,
    lines: &[Line],
    reveal: &Range<usize>,
) -> HashMap<usize, f32> {
    lines
        .iter()
        .filter(|line| line.indent > 0.0)
        .map(|line| {
            if !line.is_revealed(reveal) {
                return (line.marker.unwrap_or(line.range.start), line.indent);
            }
            let font = if line.code {
                formats.code.clone()
            } else {
                formats.base.font_id.clone()
            };
            let prefix = source[line.range.start..line.content].to_owned();
            let width = ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(prefix, font, Color32::PLACEHOLDER)
                    .size()
                    .x
            });
            (line.range.start, (line.indent - width).max(0.0))
        })
        .collect()
}

#[cfg(test)]
pub(super) fn layout(
    ui: &egui::Ui,
    source: &str,
    selection: Range<usize>,
    palette: Palette,
    wrap_width: f32,
) -> LayoutJob {
    let outline = super::hybrid_lines::outline(ui, source);
    layout_lines(ui, source, selection, palette, wrap_width, &outline)
}

pub(super) fn layout_lines(
    ui: &egui::Ui,
    source: &str,
    selection: Range<usize>,
    palette: Palette,
    wrap_width: f32,
    outline: &Outline,
) -> LayoutJob {
    let mut spans = classify(source);
    for line in &outline.lines {
        add(&mut spans, line.range.start..line.content, Kind::Syntax);
    }
    let reveal = reveal_lines(source, selection);
    let formats = Formats::new(ui, palette);
    let pads = padded_rows(source, &spans);
    let tokens = code_tokens(ui, source, &spans, palette.syntax);
    let leads = leads(ui, source, &formats, &outline.lines, &reveal);

    let mut edges = vec![
        (0, false, usize::MAX),
        (source.len(), false, usize::MAX),
        (reveal.start, false, usize::MAX),
        (reveal.end, false, usize::MAX),
    ];
    for (index, span) in spans.iter().enumerate() {
        edges.push((span.range.start, true, index));
        edges.push((span.range.end, false, index));
    }
    edges.extend(leads.keys().map(|&start| (start, false, usize::MAX)));
    for (range, _) in &tokens {
        edges.push((range.start, false, usize::MAX));
        edges.push((range.end, false, usize::MAX));
    }
    edges.sort_unstable();
    let mut active = BTreeSet::new();
    let mut job = LayoutJob::default();
    let mut previous = 0;
    let mut token = 0;
    let mut line = 0;
    for (position, start, index) in edges {
        if previous < position {
            let hidden = previous < reveal.start || previous >= reveal.end;
            let mut format = formats.span(active.iter().map(|&i: &usize| &spans[i].kind), hidden);
            while token < tokens.len() && tokens[token].0.end <= previous {
                token += 1;
            }
            if let Some((_, color)) = tokens.get(token).filter(|(r, _)| r.contains(&previous)) {
                format.color = *color;
            }
            while outline
                .lines
                .get(line)
                .is_some_and(|line| line.range.end <= previous)
            {
                line += 1;
            }
            if let Some(line) = outline.lines.get(line).filter(|line| {
                line.range.start <= previous
                    && position <= line.content
                    && line.content < line.end(source)
            }) {
                if line.block.is_some() && line.is_revealed(&reveal) {
                    format.color = formats.muted;
                    format.font_id = formats.code.clone();
                    format.line_height = None;
                } else if hidden {
                    format.line_height = Some(0.1);
                } else if line.code {
                    format.line_height = None;
                }
            }
            if let Some((first, last)) = active.iter().find_map(|&i| pads[i]) {
                let (top, bottom) = (previous <= first, previous >= last);
                if starts_line(source, previous) {
                    let rows = f32::from(u8::from(top) + u8::from(bottom));
                    format.line_height = Some(formats.code_row + formats.code_inset.y * rows);
                } else if bottom {
                    format.valign = if top {
                        egui::Align::Center
                    } else {
                        egui::Align::TOP
                    };
                }
            }
            let indent = leads.get(&previous).copied().unwrap_or(0.0);
            job.append(&source[previous..position], indent, format);
            previous = position;
        }
        if index != usize::MAX {
            if start {
                active.insert(index);
            } else {
                active.remove(&index);
            }
        }
    }
    job.wrap.max_width = wrap_width;
    align_tables(ui, &mut job, &reveal);
    job
}

struct TableMetrics {
    margin: f32,
    padding: f32,
    min_column: f32,
}

impl TableMetrics {
    fn new(ui: &egui::Ui) -> Self {
        let border = ui.visuals().widgets.noninteractive.bg_stroke.width;
        Self {
            margin: 2.0 + border,
            padding: egui::TextStyle::Body.resolve(ui.style()).size / 2.0,
            min_column: ui.spacing().interact_size.x,
        }
    }
}

struct TableRow {
    range: Range<usize>,
    cells: Vec<Range<usize>>,
    header: bool,
}

struct TableSpec {
    range: Range<usize>,
    alignments: Vec<Alignment>,
    rows: Vec<TableRow>,
}

fn parse_tables(text: &str) -> Vec<TableSpec> {
    let mut tables = Vec::new();
    let mut table: Option<TableSpec> = None;
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::Table(alignments)) => {
                table = Some(TableSpec {
                    range,
                    alignments,
                    rows: Vec::new(),
                });
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(table) = &mut table {
                    table.rows.push(TableRow {
                        range,
                        cells: Vec::new(),
                        header: matches!(event, Event::Start(Tag::TableHead)),
                    });
                }
            }
            Event::Start(Tag::TableCell) => {
                if let Some(row) = table.as_mut().and_then(|table| table.rows.last_mut()) {
                    let content = &text[range.clone()];
                    let start =
                        range.start + content.len() - content.trim_start_matches([' ', '\t']).len();
                    let end = range.start + content.trim_end_matches([' ', '\t']).len();
                    let row_end = row.range.start
                        + text[row.range.clone()].trim_end_matches(['\n', '\r']).len();
                    let end = end.min(row_end);
                    row.cells.push(start.min(end)..end);
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(table) = table.take() {
                    tables.push(table);
                }
            }
            _ => {}
        }
    }
    tables
}

fn table_columns(
    ui: &egui::Ui,
    job: &LayoutJob,
    table: &TableSpec,
    bold: Option<&FontFamily>,
) -> (Vec<Vec<f32>>, Vec<f32>) {
    let widths: Vec<Vec<f32>> = table
        .rows
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|cell| {
                    let mut measure = LayoutJob::default();
                    let first = job
                        .sections
                        .partition_point(|section| section.byte_range.end.0 <= cell.start);
                    for section in job.sections[first..]
                        .iter()
                        .take_while(|section| section.byte_range.start.0 < cell.end)
                    {
                        let start = cell.start.max(section.byte_range.start.0);
                        let end = cell.end.min(section.byte_range.end.0);
                        if start < end {
                            let mut format = section.format.clone();
                            if row.header {
                                if let Some(bold) = bold {
                                    format.font_id.family = bold.clone();
                                }
                            }
                            measure.append(&job.text[start..end], 0.0, format);
                        }
                    }
                    ui.fonts_mut(|fonts| fonts.layout_job(measure).size().x)
                })
                .collect()
        })
        .collect();
    let metrics = TableMetrics::new(ui);
    let min_column = (metrics.min_column - 2.0 * metrics.padding).max(0.0);
    let mut columns = vec![min_column; table.alignments.len()];
    if let (Some(last), Some(Alignment::None | Alignment::Left)) =
        (columns.last_mut(), table.alignments.last())
    {
        *last = 0.0;
    }
    for row in &widths {
        for (column, width) in columns.iter_mut().zip(row) {
            *column = column.max(*width);
        }
    }
    (widths, columns)
}

#[expect(clippy::too_many_lines)]
fn align_tables(ui: &egui::Ui, job: &mut LayoutJob, reveal: &Range<usize>) {
    struct Region {
        range: Range<usize>,
        hidden: bool,
        header: bool,
        padding: f32,
        collapse: bool,
    }
    let tables = parse_tables(&job.text);
    let bold = crate::fonts::bold_family(ui);
    let metrics = TableMetrics::new(ui);
    let mut regions = Vec::new();
    for table in tables {
        let (widths, columns) = table_columns(ui, job, &table, bold.as_ref());
        for (row, widths) in table.rows.iter().zip(&widths) {
            if row.range.start < reveal.end && row.range.end > reveal.start {
                continue;
            }
            let mut previous = row.range.start;
            let mut target = metrics.margin + metrics.padding;
            let mut current = 0.0;
            for (i, cell) in row.cells.iter().enumerate() {
                regions.push(Region {
                    range: previous..cell.start,
                    hidden: true,
                    header: false,
                    padding: 0.0,
                    collapse: false,
                });
                let width = widths[i];
                let offset = match table.alignments[i] {
                    Alignment::Center => (columns[i] - width) / 2.0,
                    Alignment::Right => columns[i] - width,
                    _ => 0.0,
                };
                if cell.start < cell.end {
                    regions.push(Region {
                        range: cell.clone(),
                        hidden: false,
                        header: row.header,
                        padding: (target + offset - current).max(0.0),
                        collapse: false,
                    });
                    current = target + offset + width;
                }
                target += columns[i] + 2.0 * metrics.padding;
                previous = cell.end;
            }
            regions.push(Region {
                range: previous..row.range.end,
                hidden: true,
                header: false,
                padding: 0.0,
                collapse: false,
            });
        }
        if let Some(header) = table.rows.first() {
            let start = job.text[header.range.start..]
                .find('\n')
                .map(|i| header.range.start + i + 1);
            if let Some(start) = start.filter(|start| *start < table.range.end) {
                let end = job.text[start..]
                    .find('\n')
                    .map_or(table.range.end, |i| (start + i + 1).min(table.range.end));
                if end <= reveal.start || start >= reveal.end {
                    regions.push(Region {
                        range: start..end,
                        hidden: true,
                        header: false,
                        padding: 0.0,
                        collapse: true,
                    });
                }
            }
        }
    }
    if regions.is_empty() {
        return;
    }
    regions.retain(|region| !region.range.is_empty());
    regions.sort_unstable_by_key(|region| region.range.start);
    let mut sections = Vec::new();
    for section in &job.sections {
        let start = section.byte_range.start.0;
        let end = section.byte_range.end.0;
        let mut edges = vec![start, end];
        let first = regions.partition_point(|region| region.range.end <= start);
        for region in regions[first..]
            .iter()
            .take_while(|region| region.range.start < end)
        {
            for edge in [region.range.start, region.range.end] {
                if start < edge && edge < end {
                    edges.push(edge);
                }
            }
        }
        edges.sort_unstable();
        edges.dedup();
        for pair in edges.windows(2) {
            let range = pair[0]..pair[1];
            let mut split = section_piece(section, range.clone());
            let index = regions.partition_point(|region| region.range.end <= range.start);
            if let Some(region) = regions
                .get(index)
                .filter(|region| region.range.contains(&range.start))
            {
                if region.hidden {
                    split.format.color = Color32::TRANSPARENT;
                    split.format.font_id.size = 0.1;
                    split.format.background = Color32::TRANSPARENT;
                    if region.collapse {
                        split.format.line_height = Some(0.1);
                    }
                } else {
                    if range.start == region.range.start {
                        split.leading_space += region.padding;
                    }
                    if region.header {
                        if let Some(bold) = &bold {
                            split.format.font_id.family = bold.clone();
                        }
                    }
                }
            }
            sections.push(split);
        }
    }
    job.sections = sections;
}

fn code_tokens(
    ui: &egui::Ui,
    source: &str,
    spans: &[Span],
    theme: &str,
) -> Vec<(Range<usize>, Color32)> {
    let mut blocks: Vec<(usize, &str, Vec<Range<usize>>)> = Vec::new();
    let mut block = 0;
    for span in spans {
        match &span.kind {
            Kind::Code => block = span.range.end,
            Kind::CodeBlock(language) => match blocks.last_mut() {
                Some((end, _, lines)) if *end == block => lines.push(span.range.clone()),
                _ => blocks.push((block, language, vec![span.range.clone()])),
            },
            _ => {}
        }
    }
    let mut tokens = Vec::new();
    ui.ctx().memory_mut(|memory| {
        let highlights = memory.caches.cache::<Highlights>();
        for (_, language, lines) in blocks {
            let code: String = lines.iter().map(|line| &source[line.clone()]).collect();
            let mut highlighted = highlights
                .get((theme, language, code.as_str()))
                .iter()
                .peekable();
            let mut offset = 0;
            for line in lines {
                let end = offset + line.len();
                while let Some((token, color)) = highlighted.next_if(|(token, _)| token.start < end)
                {
                    tokens.push((
                        line.start + token.start - offset..line.start + token.end.min(end) - offset,
                        *color,
                    ));
                }
                offset = end;
            }
        }
    });
    tokens
}

#[expect(clippy::too_many_lines)]
fn paint_tables(
    ui: &egui::Ui,
    output: &TextEditOutput,
    painter: &egui::Painter,
    outline: &Outline,
    active: &Range<usize>,
) {
    use egui::epaint::text::cursor::CCursor;

    let galley = &output.galley;
    let source = &galley.job.text;
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    let origin = output.galley_pos.to_vec2();
    let clip = painter.clip_rect();
    let bold = crate::fonts::bold_family(ui);

    let mut cursor = (0_usize, 0_usize);
    let mut chars_at = |byte: usize| {
        if byte < cursor.0 {
            cursor = (0, 0);
        }
        cursor.1 += source[cursor.0..byte].chars().count();
        cursor.0 = byte;
        cursor.1
    };

    for table in parse_tables(source) {
        if table.range.start < active.start || table.range.end > active.end {
            continue;
        }
        let (_, columns) = table_columns(ui, &galley.job, &table, bold.as_ref());
        let metrics = TableMetrics::new(ui);
        let mut lefts = Vec::with_capacity(columns.len());
        let mut x = metrics.margin;
        for width in &columns {
            lefts.push(x);
            x += width + 2.0 * metrics.padding;
        }
        let table_width = x + metrics.margin;
        let row_padding = egui_commonmark::table_row_gap(ui) / 2.0;

        let mut runs: Vec<Vec<(f32, f32, bool)>> = vec![Vec::new()];
        let row_x = outline
            .line_at(table.range.start)
            .map_or(0.0, |line| line.indent);
        let mut wrapped = false;
        for (index, row) in table.rows.iter().enumerate() {
            let rendered = source[row.range.clone()].find('|').is_some_and(|pipe| {
                galley
                    .job
                    .format_at_byte(egui::epaint::text::ByteIndex(row.range.start + pipe))
                    .color
                    == Color32::TRANSPARENT
            });
            let Some(last) = row.cells.last() else {
                continue;
            };
            if !rendered {
                if !runs.last().is_some_and(Vec::is_empty) {
                    runs.push(Vec::new());
                }
                continue;
            }
            let start = galley.pos_from_cursor(CCursor::new(chars_at(row.range.start)));
            let end = galley.pos_from_cursor(CCursor::new(chars_at(last.end)));
            wrapped |= (start.top() - end.top()).abs() > 0.5;
            if let Some(run) = runs.last_mut() {
                run.push((
                    start.top(),
                    start.bottom().max(end.bottom()),
                    index % 2 == 1,
                ));
            }
            if row.header {
                let delimiter = source[row.range.start..]
                    .find('\n')
                    .map(|i| row.range.start + i + 1)
                    .filter(|start| *start < table.range.end);
                let revealed = delimiter.is_some_and(|start| {
                    galley
                        .job
                        .format_at_byte(egui::epaint::text::ByteIndex(start))
                        .color
                        != Color32::TRANSPARENT
                });
                if revealed {
                    runs.push(Vec::new());
                }
            }
        }
        if wrapped {
            continue;
        }
        for run in runs.iter().filter(|run| !run.is_empty()) {
            let (Some(first), Some(last)) = (run.first(), run.last()) else {
                continue;
            };
            let frame = egui::Rect::from_min_max(
                egui::pos2(row_x, first.0 - row_padding),
                egui::pos2(row_x + table_width, last.1 + row_padding),
            )
            .translate(origin);
            if frame.bottom() < clip.top() || frame.top() > clip.bottom() {
                continue;
            }
            let inside = frame.shrink(stroke.width);
            for (top, bottom, _) in run.iter().filter(|(_, _, striped)| *striped) {
                let row = egui::Rangef::new(top - row_padding, bottom + row_padding);
                painter.rect_filled(
                    egui::Rect::from_x_y_ranges(
                        inside.x_range(),
                        egui::Rangef::new(row.min + origin.y, row.max + origin.y),
                    )
                    .intersect(inside),
                    0.0,
                    ui.visuals().faint_bg_color,
                );
            }
            painter.rect_stroke(
                frame,
                ui.style().noninteractive().corner_radius,
                stroke,
                egui::StrokeKind::Inside,
            );
            for pair in run.windows(2) {
                let y = f32::midpoint(pair[0].1, pair[1].0) + origin.y;
                painter.hline(inside.x_range(), y, stroke);
            }
            for left in lefts.iter().skip(1) {
                let x = row_x + left + origin.x;
                painter.vline(x, inside.y_range(), stroke);
            }
        }
    }
}

fn paint_code_blocks(
    ui: &egui::Ui,
    output: &TextEditOutput,
    spans: &[Span],
    outline: &Outline,
    active: &Range<usize>,
) {
    let source = &output.galley.job.text;
    let inset = egui_commonmark::code_inset(ui).x;
    let column = output.response.response.rect;
    for span in spans {
        if span.kind != Kind::Boxed
            || span.range.start < active.start
            || span.range.end > active.end
        {
            continue;
        }
        let end = span.range.start + source[span.range.clone()].trim_end().len();
        let indent = outline
            .line_at(span.range.start)
            .map_or(0.0, |line| line.indent);
        let right = if indent > 0.0 {
            column.right()
        } else {
            column.right() + inset
        };
        ui.painter().rect(
            egui::Rect::from_min_max(
                egui::pos2(
                    output.galley_pos.x + indent - inset,
                    row_rect(output, span.range.start).top(),
                ),
                egui::pos2(right, row_rect(output, end).bottom()),
            ),
            ui.style().noninteractive().corner_radius,
            ui.visuals().extreme_bg_color,
            ui.visuals().widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
}

#[expect(clippy::too_many_lines)]
pub(super) fn paint_markers(
    ui: &egui::Ui,
    output: &TextEditOutput,
    outline: &Outline,
    active: Range<usize>,
) {
    let source = &output.galley.job.text;
    let overhang = ui.text_style_height(&egui::TextStyle::Body);
    let clip = output
        .response
        .response
        .rect
        .expand2(egui::vec2(overhang, 0.0))
        .intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(clip);
    let spans = classify(source);
    paint_tables(ui, output, &painter, outline, &active);
    paint_code_blocks(ui, output, &spans, outline, &active);
    paint_quotes(ui, output, outline, &active);
    let row_height = egui_commonmark::body_row_height(ui);
    let mut previous_byte = 0;
    let mut character = 0;
    let mut row_index = 0;
    let mut row_character = 0;
    let sections = &output.galley.job.sections;
    let mut section_index = 0;

    for span in spans {
        if !matches!(
            span.kind,
            Kind::ListMarker(..) | Kind::TaskMarker(_) | Kind::Rule
        ) || span.range.start < active.start
            || span.range.end > active.end
        {
            continue;
        }
        while section_index < sections.len()
            && sections[section_index].byte_range.end.0 <= span.range.start
        {
            section_index += 1;
        }
        if !sections
            .get(section_index)
            .is_some_and(|section| section.format.color == Color32::TRANSPARENT)
        {
            continue;
        }
        character += source[previous_byte..span.range.start].chars().count();
        previous_byte = span.range.start;
        let index = character
            + if matches!(span.kind, Kind::ListMarker(..) | Kind::TaskMarker(_)) {
                source[span.range.clone()].chars().count()
            } else {
                0
            };
        while row_index + 1 < output.galley.rows.len()
            && row_character
                + output.galley.rows[row_index]
                    .char_count_including_newline()
                    .0
                <= index
        {
            row_character += output.galley.rows[row_index]
                .char_count_including_newline()
                .0;
            row_index += 1;
        }
        let cursor = egui::epaint::text::cursor::LayoutCursor {
            row: row_index,
            column: (index - row_character).into(),
        };
        let rect = output
            .galley
            .pos_from_layout_cursor(&cursor)
            .translate(output.galley_pos.to_vec2());
        if rect.bottom() < clip.top() || rect.top() > clip.bottom() {
            continue;
        }
        if span.kind == Kind::Rule {
            painter.hline(
                rect.left()..=output.response.response.rect.right().min(clip.right()),
                rect.center().y,
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
            continue;
        }
        let Some(item) = outline
            .items
            .partition_point(|item| item.range.start <= span.range.start)
            .checked_sub(1)
            .map(|index| &outline.items[index])
        else {
            continue;
        };
        let number = match span.kind {
            Kind::ListMarker(number, _) => number,
            _ => None,
        };
        let checkbox = matches!(span.kind, Kind::TaskMarker(_)) && item.checkbox > 0.0;
        let width = if checkbox {
            ui.spacing().icon_width
        } else {
            egui_commonmark::list_marker_width(ui, number)
        };
        let slot = egui::Rect::from_min_size(
            egui::pos2(
                output.galley_pos.x + item.x
                    - egui_commonmark::LIST_GAP
                    - if checkbox { 0.0 } else { item.checkbox }
                    - width,
                rect.top(),
            ),
            egui::vec2(width, row_height),
        );
        let color = ui.visuals().strong_text_color();
        match span.kind {
            Kind::TaskMarker(checked) => paint_checkbox(ui, &painter, slot, checked),
            Kind::ListMarker(None, depth) => {
                let radius = ui.text_style_height(&egui::TextStyle::Body) / 6.0;
                if depth > 1 {
                    painter.circle_stroke(slot.center(), radius, Stroke::new(0.6, color));
                } else {
                    painter.circle_filled(slot.center(), radius, color);
                }
            }
            Kind::ListMarker(Some(number), _) => {
                painter.text(
                    slot.right_center(),
                    egui::Align2::RIGHT_CENTER,
                    format!("{number}."),
                    egui::TextStyle::Body.resolve(ui.style()),
                    color,
                );
            }
            _ => {}
        }
    }
}

fn paint_checkbox(ui: &egui::Ui, painter: &egui::Painter, slot: egui::Rect, checked: bool) {
    let icon = egui::Rect::from_center_size(
        slot.center(),
        egui::vec2(ui.spacing().icon_width, slot.height()),
    );
    let (small, big) = ui.spacing().icon_rectangles(icon);
    let visuals = ui.style().visuals.noninteractive();
    painter.rect(
        big.expand(visuals.expansion),
        visuals.corner_radius,
        visuals.bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    if checked {
        painter.line(
            vec![
                small.left_center(),
                small.center_bottom(),
                small.right_top(),
            ],
            visuals.fg_stroke,
        );
    }
}

fn paint_quotes(ui: &egui::Ui, output: &TextEditOutput, outline: &Outline, active: &Range<usize>) {
    let source = &output.galley.job.text;
    for quote in &outline.quotes {
        if quote.range.start < active.start || quote.range.end > active.end {
            continue;
        }
        let text = &source[quote.range.clone()];
        let text = text.trim_end_matches(['>', ' ', '\t', '\r', '\n']);
        let x = output.galley_pos.x + quote.x;
        let top = row_rect(output, quote.range.start).top() + QUOTE_BAR_INSET;
        let bottom = row_rect(output, quote.range.start + text.len()).bottom() - QUOTE_BAR_INSET;
        paint_quote_bar(ui, x, egui::Rangef::new(top, bottom));
    }
}

pub(super) fn paint_quote_bar(ui: &egui::Ui, x: f32, y: egui::Rangef) {
    let stroke = Stroke::new(QUOTE_BAR_WIDTH, ui.visuals().weak_text_color());
    ui.painter().vline(x, y, stroke);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::text::CCursor;

    #[test]
    fn hidden_heading_prefix_aligns_with_body() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for marker in ["# ", "###   ", "######\t"] {
                let source = format!("cursor\n{marker}Heading\nbody");
                let job = layout(
                    ui,
                    &source,
                    0..0,
                    crate::theme::Theme::Dark.palette(),
                    400.0,
                );
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let heading = galley.pos_from_cursor(CCursor::new(source.find("Heading").unwrap()));
                let body = galley.pos_from_cursor(CCursor::new(source.find("body").unwrap()));
                assert!(
                    (heading.left() - body.left()).abs() < 0.5,
                    "{marker:?}: heading={heading:?}, body={body:?}"
                );
            }
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn hidden_setext_underlines_collapse_and_reveal_for_editing() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for underline in ["----", "===="] {
                for ending in ["\n", "\r\n", ""] {
                    let source = format!("cursor\n\nHeading\n{underline}{ending}");
                    let start = source.find(underline).unwrap();
                    for (selection, hidden) in [(0..0, true), (start..start, false)] {
                        let job = layout(
                            ui,
                            &source,
                            selection,
                            crate::theme::Theme::Dark.palette(),
                            400.0,
                        );
                        assert_eq!(job.text, source);
                        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                        let row = &galley.rows[3];
                        if hidden {
                            assert!(row.rect().height() <= 1.0, "{source:?}: {:?}", row.rect());
                        } else {
                            assert!(row.rect().height() > 10.0);
                        }
                    }
                }
            }
        })
        .drop_without_applying_deltas();
    }

    fn show_markers(ui: &mut egui::Ui, text: &mut String) {
        let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, width| {
            let job = layout(
                ui,
                buffer.as_str(),
                0..0,
                crate::theme::Theme::Dark.palette(),
                width,
            );
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let edit = egui::TextEdit::multiline(text)
            .desired_width(400.0)
            .layouter(&mut layouter)
            .show(ui);
        let outline = crate::app::hybrid_lines::outline(ui, &edit.galley.job.text);
        paint_markers(ui, &edit, &outline, 0..usize::MAX);
    }

    #[test]
    fn bullets_use_preview_circles_and_parser_nesting() {
        let ctx = egui::Context::default();
        let mut text = "cursor\n- outer\n  - inner\n    - deepest\n\n> - quoted\n\n1. ordered\n   - nested under ordered\n\n- [ ] task\n".to_owned();
        let mut radius = 0.0;
        let mut color = Color32::TRANSPARENT;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            radius = ui.text_style_height(&egui::TextStyle::Body) / 6.0;
            color = ui.visuals().strong_text_color();
            show_markers(ui, &mut text);
        });
        let circles: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Circle(circle) => Some(*circle),
                _ => None,
            })
            .collect();
        output.drop_without_applying_deltas();
        assert_eq!(circles.len(), 5);
        for (circle, nested) in circles.iter().zip([false, true, true, false, true]) {
            assert!((circle.radius - radius).abs() < 0.01);
            if nested {
                assert_eq!(circle.fill, Color32::TRANSPARENT);
                assert_eq!(circle.stroke.color, color);
                assert!((circle.stroke.width - 0.6).abs() < 0.01);
            } else {
                assert_eq!(circle.fill, color);
            }
        }
    }

    #[test]
    fn table_columns_align_and_active_rows_reveal_source() {
        egui::__run_test_ui(|ui| {
            let source =
                "cursor\n\n| Name | Value |\n| :--- | ---: |\n| A | 1 |\n| Longer | 22 |\n";
            let make = |selection| {
                layout(
                    ui,
                    source,
                    selection,
                    crate::theme::Theme::Dark.palette(),
                    900.0,
                )
            };
            let job = make(0..0);
            assert_eq!(job.text, source);
            job.debug_sanity_check();
            let pipe = source.find('|').unwrap();
            assert_eq!(
                job.format_at_byte(egui::epaint::text::ByteIndex(pipe))
                    .color,
                Color32::TRANSPARENT
            );
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            let right = |needle: &str| {
                let byte = source.find(needle).unwrap() + needle.len();
                galley
                    .pos_from_cursor(CCursor::new(source[..byte].chars().count()))
                    .left()
            };
            assert!((right("1") - right("22")).abs() < 2.0);
            let active = make(source[..pipe].chars().count()..source[..pipe].chars().count());
            assert_ne!(
                active
                    .format_at_byte(egui::epaint::text::ByteIndex(pipe))
                    .color,
                Color32::TRANSPARENT
            );
        });
    }

    #[test]
    fn tasks_and_ordered_lists_keep_parser_numbers_and_source_offsets() {
        let source = "cursor\n- normal\n- [ ] 中文 task\n  - [x] nested\n\n7. first\n1. second\n\n   3. nested\n   1. next\n1. last\n";
        let spans = classify(source);
        let numbers: Vec<_> = spans
            .iter()
            .filter_map(|span| match span.kind {
                Kind::ListMarker(Some(number), _) => Some(number),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, [7, 8, 3, 4, 9]);
        assert_eq!(
            spans
                .iter()
                .filter(|span| matches!(span.kind, Kind::ListMarker(None, _)))
                .count(),
            1
        );
        assert_eq!(
            spans
                .iter()
                .filter(|span| matches!(span.kind, Kind::TaskMarker(_)))
                .count(),
            2
        );
        for span in spans {
            assert!(source.is_char_boundary(span.range.start));
            assert!(source.is_char_boundary(span.range.end));
        }
    }

    #[test]
    fn classifier_detects_atx_levels_and_ignores_fenced_heading_text() {
        let source = "# One\n## Two\n###### Six\n\n```md\n# code\n```\n";
        let levels: Vec<_> = classify(source)
            .iter()
            .filter_map(|span| match span.kind {
                Kind::Heading(level) => Some(level),
                _ => None,
            })
            .collect();
        assert_eq!(levels, vec![1, 2, 6]);
    }

    #[test]
    fn classifier_finds_nested_emphasis_code_strike_and_link_syntax() {
        let source = "**bold *italic*** __also bold__ `中文` ~~gone~~ [label](url)";
        let spans = classify(source);
        for (kind, expected) in [
            (Kind::Bold, "**bold *italic***"),
            (Kind::Bold, "__also bold__"),
            (Kind::Italic, "*italic*"),
            (Kind::Code, "`中文`"),
            (Kind::Strike, "~~gone~~"),
            (Kind::Link, "[label](url)"),
        ] {
            assert!(
                spans
                    .iter()
                    .any(|s| s.kind == kind && &source[s.range.clone()] == expected),
                "{kind:?}: {expected}"
            );
        }
        assert!(spans
            .iter()
            .any(|s| s.kind == Kind::Syntax && &source[s.range.clone()] == "](url)"));
    }

    #[test]
    fn single_tilde_strike_keeps_unicode_syntax_boundaries_valid() {
        let source = "start\n~中~ ~~文~~";
        for span in classify(source) {
            assert!(source.is_char_boundary(span.range.start), "{span:?}");
            assert!(source.is_char_boundary(span.range.end), "{span:?}");
        }
        egui::__run_test_ui(|ui| {
            let job = layout(ui, source, 0..0, crate::theme::Theme::Dark.palette(), 400.0);
            assert_eq!(job.text, source);
        });
    }

    #[test]
    fn unfinished_fence_never_hides_literal_backticks_or_tildes() {
        egui::__run_test_ui(|ui| {
            for source in [
                "cursor\n````rust\nfoo\n`bar\n",
                "cursor\n~~~txt\nfoo\n~bar\n",
                "cursor\n> ```txt\n> literal\n> ```\n",
            ] {
                let job = layout(ui, source, 0..0, crate::theme::Theme::Dark.palette(), 400.0);
                let word = source
                    .find("bar")
                    .or_else(|| source.find("literal"))
                    .expect("code content");
                assert!(
                    job.format_at_byte(egui::epaint::text::ByteIndex(word))
                        .font_id
                        .size
                        > 1.0,
                    "{source}"
                );
                if source.contains("> ```") {
                    let closing = source.rfind("```").expect("closing fence");
                    assert_eq!(
                        job.format_at_byte(egui::epaint::text::ByteIndex(closing))
                            .color,
                        Color32::TRANSPARENT
                    );
                }
            }
        });
    }

    #[test]
    fn nested_quote_markers() {
        egui::__run_test_ui(|ui| {
            let source = "cursor\n> > **inner**\n> > tail\n";
            let job = layout(ui, source, 0..0, crate::theme::Theme::Dark.palette(), 400.0);
            for (byte, _) in source.match_indices('>') {
                assert_eq!(
                    job.format_at_byte(egui::epaint::text::ByteIndex(byte))
                        .color,
                    Color32::TRANSPARENT,
                    "marker at {byte}"
                );
            }
            let bold = source.find("**").expect("inline syntax");
            assert!(job
                .sections
                .iter()
                .filter(|s| s.byte_range.start.0 == bold)
                .all(|s| s.leading_space == 0.0));
        });
    }

    #[test]
    fn list_gutter_fits_long_numbered_labels() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let source = "cursor\n1. short\n\nparagraph\n\n123456789. long\n";
            let job = layout(ui, source, 0..0, crate::theme::Theme::Dark.palette(), 400.0);
            let gutter = |text: &str| {
                let start = source.find(text).expect("list item");
                job.sections
                    .iter()
                    .filter(|s| s.byte_range.start.0 == start)
                    .map(|s| s.leading_space)
                    .fold(0.0_f32, f32::max)
            };
            assert!(gutter("123456789.") > gutter("1."));
            let rendered = egui_commonmark::list_indent(ui, false, Some(123_456_789), false);
            assert!((gutter("123456789.") - rendered).abs() < 0.5);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn unicode_selection_reveals_lines() {
        let source = "# 中文\r\n**bold**\n`code`\nlast";
        assert_eq!(&source[reveal_lines(source, 3..3)], "# 中文\r\n");
        assert_eq!(&source[reveal_lines(source, 8..18)], "**bold**\n`code`\n");
        assert_eq!(
            &source[reveal_lines(source, usize::MAX..usize::MAX)],
            "last"
        );
    }

    #[test]
    fn classifier_uses_parser_context_for_lists_quotes_fences_and_rules() {
        let source =
            "- item\n  - nested\n\n1. numbered\n\n> quoted\n\n---\n\n```rust\nlet x = 1;\n```\n";
        let spans = classify(source);
        assert_eq!(
            spans
                .iter()
                .filter(|s| matches!(s.kind, Kind::ListMarker(..)))
                .count(),
            3
        );
        assert!(spans.iter().any(|s| s.kind == Kind::Quote));
        assert!(spans.iter().any(|s| s.kind == Kind::Rule));
        assert!(spans
            .iter()
            .any(|s| matches!(&s.kind, Kind::CodeBlock(lang) if lang == "rust")));
    }

    #[test]
    fn layout_preserves_source() {
        egui::__run_test_ui(|ui| {
            let source = "cursor\n# Heading\n**bold** *italic* `code` ~~strike~~ [link](url)\n> quote\n- item\n---\n";
            let job = layout(ui, source, 0..0, crate::theme::Theme::Dark.palette(), 400.0);
            assert_eq!(job.text, source);
            job.debug_sanity_check();
            let format = |text: &str| {
                job.format_at_byte(egui::epaint::text::ByteIndex(
                    source.find(text).expect("span"),
                ))
            };
            assert!(format("Heading").font_id.size > format("cursor").font_id.size);
            assert!(format("italic").italics);
            assert_eq!(format("code").font_id.family, FontFamily::Monospace);
            assert_ne!(format("code").background, Color32::TRANSPARENT);
            assert!(format("strike").strikethrough.width > 0.0);
            assert!(format("link").underline.width > 0.0);
            assert_eq!(format("**").color, Color32::TRANSPARENT);
            assert!(format("**").font_id.size < 1.0);
            assert!(job.sections.iter().any(|s| s.leading_space > 0.0));
        });
    }

    #[test]
    fn layout_reveals_selected_lines_and_retains_cursor_mapping() {
        egui::__run_test_ui(|ui| {
            let source = "start\n**bold** and `code`\n# Heading";
            let hidden = layout(ui, source, 0..0, crate::theme::Theme::Dark.palette(), 400.0);
            let revealed = layout(
                ui,
                source,
                8..23,
                crate::theme::Theme::Dark.palette(),
                400.0,
            );
            let marker = egui::epaint::text::ByteIndex(source.find("**").expect("marker"));
            assert_eq!(hidden.format_at_byte(marker).color, Color32::TRANSPARENT);
            assert_ne!(revealed.format_at_byte(marker).color, Color32::TRANSPARENT);
            let index = source.find("and").expect("content") + 1;
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(hidden));
            let cursor = CCursor::new(index);
            let point = galley.pos_from_cursor(cursor).center().to_vec2();
            assert_eq!(galley.cursor_from_pos(point).index.0, index);
        });
    }

    fn rich_frame(
        ctx: &egui::Context,
        text: &mut String,
        events: Vec<egui::Event>,
        wrap: bool,
    ) -> egui::text_edit::TextEditOutput {
        let id = egui::Id::unique("rich_edit_test");
        let mut output = None;
        ctx.run_ui(
            egui::RawInput {
                events,
                ..egui::RawInput::default()
            },
            |ui| {
                ui.set_max_width(240.0);
                let selection = egui::text_edit::TextEditState::load(ctx, id)
                    .and_then(|state| state.cursor.char_range())
                    .map_or(0..0, |r| r.primary.index.0..r.secondary.index.0);
                let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, width| {
                    let job = layout(
                        ui,
                        buffer.as_str(),
                        selection.clone(),
                        crate::theme::Theme::Dark.palette(),
                        if wrap { width } else { f32::INFINITY },
                    );
                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                };
                output = Some(
                    egui::TextEdit::multiline(text)
                        .id(id)
                        .desired_width(240.0)
                        .code_editor()
                        .layouter(&mut layouter)
                        .show(ui),
                );
            },
        )
        .drop_without_applying_deltas();
        output.expect("text editor output")
    }

    #[test]
    fn unicode_cursor_mapping() {
        let ctx = egui::Context::default();
        let mut text = "start\n**héllo** world\nlast".to_owned();
        let id = egui::Id::unique("rich_edit_test");
        ctx.memory_mut(|memory| memory.request_focus(id));
        let initial = rich_frame(&ctx, &mut text, vec![], true);
        let target = text[..text.find("world").expect("word") + 2]
            .chars()
            .count();
        let pos = initial
            .galley
            .pos_from_cursor(CCursor::new(target))
            .center()
            + initial.galley_pos.to_vec2();
        let button = |pressed| crate::app::tests::primary(pos, pressed);
        rich_frame(
            &ctx,
            &mut text,
            vec![egui::Event::PointerMoved(pos), button(true)],
            true,
        );
        let clicked = rich_frame(&ctx, &mut text, vec![button(false)], true);
        assert_eq!(
            clicked
                .cursor_range
                .expect("clicked cursor")
                .primary
                .index
                .0,
            target
        );
        let revealed = rich_frame(&ctx, &mut text, vec![], true);
        assert_eq!(
            revealed
                .cursor_range
                .expect("revealed cursor")
                .primary
                .index
                .0,
            target
        );

        for distance in 1..=10 {
            let event = crate::app::tests::key(egui::Key::ArrowLeft, egui::Modifiers::NONE);
            let output = rich_frame(&ctx, &mut text, vec![event], true);
            assert_eq!(
                output.cursor_range.expect("arrow cursor").primary.index.0,
                target - distance
            );
        }
        assert_eq!(text, "start\n**héllo** world\nlast");
    }

    #[test]
    fn rich_editor_respects_word_wrap_without_altering_source() {
        let ctx = egui::Context::default();
        let mut text = format!("cursor\n{}", "**long** text ".repeat(30));
        let wrapped = rich_frame(&ctx, &mut text, vec![], true);
        let unwrapped = rich_frame(&ctx, &mut text, vec![], false);
        assert_eq!(wrapped.galley.job.text, text);
        assert!(wrapped.galley.rows.len() > unwrapped.galley.rows.len());
        assert!(unwrapped.galley.job.wrap.max_width.is_infinite());
    }

    #[test]
    fn marker_painting_clips_long_lists_and_preserves_source() {
        let ctx = egui::Context::default();
        crate::fonts::install_cjk_fallback(&ctx);
        crate::fonts::install_bold_family(&ctx);
        let mut text = format!("# cursor\n{}", "- item\n".repeat(4000));
        let original = text.clone();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_clip_rect(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500.0, 200.0),
            ));
            show_markers(ui, &mut text);
        });
        let bullets = output
            .shapes
            .iter()
            .filter(|shape| matches!(&shape.shape, egui::Shape::Circle(_)))
            .count();
        output.drop_without_applying_deltas();
        assert!(
            bullets > 0 && bullets < 20,
            "only visible bullets should be painted: {bullets}"
        );
        assert_eq!(text, original);
    }
}
