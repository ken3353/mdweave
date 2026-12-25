use std::ops::Range;
use std::sync::Arc;

use egui::emath::GuiRounding as _;
use egui::text::{ByteIndex, LayoutJob, LayoutSection};
use egui::Galley;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Container {
    Quote,
    Item { number: Option<u64>, task: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Gap {
    always: bool,
    heading: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Line {
    pub range: Range<usize>,
    pub content: usize,
    pub marker: Option<usize>,
    pub indent: f32,
    pub code: bool,
    pub block: Option<Range<usize>>,
    above: f32,
    pub below: f32,
    inset: f32,
    height: Option<f32>,
    min_height: f32,
    blank: bool,
    table_row: Option<[f32; 2]>,
    gap: Option<Gap>,
}

impl Line {
    pub(super) fn end(&self, text: &str) -> usize {
        self.range.end - usize::from(text[self.range.clone()].ends_with('\n'))
    }

    fn is_plain(&self) -> bool {
        self.indent == 0.0
            && self.above == 0.0
            && self.below == 0.0
            && self.min_height == 0.0
            && self.height.is_none()
    }

    pub(super) fn is_revealed(&self, reveal: &Range<usize>) -> bool {
        self.touches(reveal)
            || self
                .block
                .as_ref()
                .is_some_and(|block| block.start < reveal.end && reveal.start < block.end)
    }

    fn touches(&self, range: &Range<usize>) -> bool {
        if self.range.is_empty() {
            return range.end >= self.range.start;
        }
        self.range.start < range.end && self.range.end > range.start
    }
}

#[derive(Clone, Debug)]
pub(super) struct Placed {
    pub range: Range<usize>,
    pub x: f32,
    pub checkbox: f32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Outline {
    pub lines: Vec<Line>,
    pub items: Vec<Placed>,
    pub quotes: Vec<Placed>,
}

fn split(text: &str) -> Vec<Line> {
    let mut start = 0;
    let mut lines: Vec<Line> = text
        .split_inclusive('\n')
        .map(|line| {
            let range = start..start + line.len();
            start = range.end;
            Line {
                blank: line.trim_start_matches([' ', '\t', '>']).trim().is_empty(),
                content: usize::MAX,
                range,
                ..Line::default()
            }
        })
        .collect();
    if text.is_empty() || text.ends_with('\n') {
        lines.push(Line {
            range: start..start,
            content: start,
            blank: true,
            ..Line::default()
        });
    }
    lines
}

struct Geometry<'a> {
    ui: &'a egui::Ui,
    code_inset: f32,
}

impl Geometry<'_> {
    fn indent(&self, containers: &[Container]) -> f32 {
        let mut x = 0.0;
        let mut nested = false;
        for container in containers {
            match container {
                Container::Quote => {
                    x += egui_commonmark::quote_indent(self.ui);
                    nested = false;
                }
                Container::Item { number, task } => {
                    x += egui_commonmark::list_indent(self.ui, nested, *number, *task);
                    nested = true;
                }
            }
        }
        x
    }
}

fn skip_prefix(text: &str, range: Range<usize>, quotes: usize) -> usize {
    let mut rest = &text[range.clone()];
    for _ in 0..quotes {
        let Some(quoted) = rest.trim_start_matches([' ', '\t']).strip_prefix('>') else {
            break;
        };
        rest = quoted;
    }
    rest = rest.trim_start_matches([' ', '\t']);
    range.end - rest.len()
}

pub(super) fn item_number(lists: &mut [Option<u64>]) -> Option<u64> {
    let next = lists.last_mut()?.as_mut()?;
    let number = *next;
    *next = next.saturating_add(1);
    Some(number)
}

fn starts_block(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::Item
            | Tag::List(_)
            | Tag::Table(_)
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
    )
}

#[expect(clippy::too_many_lines)]
pub(super) fn outline(ui: &egui::Ui, text: &str) -> Outline {
    let geometry = Geometry {
        ui,
        code_inset: egui_commonmark::code_inset(ui).x,
    };
    let row = egui_commonmark::body_row_height(ui);
    let padding = egui_commonmark::table_row_gap(ui) / 2.0;
    let border = ui.visuals().widgets.noninteractive.bg_stroke.width;
    let mut lines = split(text);
    let mut items = Vec::new();
    let mut quotes = Vec::new();
    let starts: Vec<usize> = lines.iter().map(|line| line.range.start).collect();
    let line_at = |byte: usize| starts.partition_point(|&start| start <= byte) - 1;
    let lines_in = |range: &Range<usize>| {
        line_at(range.start)..line_at(range.end.saturating_sub(1).max(range.start)) + 1
    };

    let mut stacks: Vec<Vec<Container>> = vec![Vec::new()];
    let mut stack_of = vec![0_usize; lines.len()];
    let mut containers: Vec<Container> = Vec::new();
    let mut lists = Vec::new();
    let mut code = false;
    let mut footnote = 0_usize;

    for (event, range) in
        Parser::new_ext(text, egui_commonmark::parser_options()).into_offset_iter()
    {
        let first = line_at(range.start);
        let block = match &event {
            Event::Start(tag) => starts_block(tag),
            Event::Rule => true,
            _ => false,
        };
        if block && lines[first].gap.is_none() && footnote == 0 {
            let in_item = matches!(containers.last(), Some(Container::Item { .. }));
            let item = matches!(event, Event::Start(Tag::Item));
            lines[first].gap = Some(Gap {
                always: !in_item && !item,
                heading: !in_item && matches!(event, Event::Start(Tag::Heading { .. })),
            });
        }
        match &event {
            Event::Start(tag) => match tag {
                Tag::List(number) => lists.push(*number),
                Tag::BlockQuote(_) | Tag::Item => {
                    let container = if matches!(tag, Tag::Item) {
                        Container::Item {
                            number: item_number(&mut lists),
                            task: false,
                        }
                    } else {
                        quotes.push(Placed {
                            range: range.clone(),
                            x: geometry.indent(&containers),
                            checkbox: 0.0,
                        });
                        Container::Quote
                    };
                    containers.push(container);
                    if matches!(container, Container::Item { .. }) {
                        items.push(Placed {
                            range: range.clone(),
                            x: geometry.indent(&containers),
                            checkbox: 0.0,
                        });
                        lines[first].marker = Some(range.start);
                    }
                    stacks.push(containers.clone());
                    for index in lines_in(&range) {
                        stack_of[index] = stacks.len() - 1;
                    }
                }
                Tag::CodeBlock(kind) => {
                    code = true;
                    let prefix = lines[first].range.start..range.start;
                    let indented =
                        matches!(kind, CodeBlockKind::Indented) && text[prefix].trim().is_empty();
                    for index in lines_in(&range) {
                        lines[index].inset = geometry.code_inset;
                        lines[index].code = index != first || indented;
                        lines[index].block = indented.then(|| range.clone());
                    }
                }
                Tag::Heading { .. } => lines[first].min_height = row,
                Tag::TableHead => lines[first].table_row = Some([padding + border, padding]),
                Tag::TableRow => lines[first].table_row = Some([padding; 2]),
                Tag::FootnoteDefinition(_) => footnote += 1,
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::List(_) => {
                    lists.pop();
                }
                TagEnd::BlockQuote(_) | TagEnd::Item => {
                    containers.pop();
                }
                TagEnd::CodeBlock => code = false,
                TagEnd::Table => {
                    let mut rows = lines[lines_in(&range)].iter_mut().rev();
                    if let Some(row) = rows.find_map(|line| line.table_row.as_mut()) {
                        row[1] += border;
                    }
                }
                TagEnd::FootnoteDefinition => footnote -= 1,
                _ => {}
            },
            _ => {}
        }
        match &event {
            Event::End(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::Start(Tag::List(_) | Tag::Item | Tag::BlockQuote(_)) => {}
            Event::TaskListMarker(_) => {
                if let (Some(Container::Item { number, task }), Some(item)) =
                    (containers.last_mut(), items.last_mut())
                {
                    *task = true;
                    if number.is_some() {
                        item.checkbox = egui_commonmark::checkbox_width(ui);
                    }
                    item.x = geometry.indent(&containers);
                    if let Some(stack) = stacks.last_mut() {
                        stack.clone_from(&containers);
                    }
                }
                let rest = &text[range.end..lines[first].range.end];
                lines[first].content =
                    range.end + rest.len() - rest.trim_start_matches([' ', '\t']).len();
            }
            Event::Text(_) | Event::Html(_) if code || matches!(event, Event::Html(_)) => {
                for index in lines_in(&range) {
                    lines[index].content = lines[index].range.start.max(range.start);
                }
            }
            _ => {
                if lines[first].content == usize::MAX {
                    lines[first].content = range.start;
                }
            }
        }
    }

    for (line, stack) in lines.iter_mut().zip(&stack_of) {
        let mut stack = stacks[*stack].as_slice();
        if line.blank {
            let markers = text[line.range.clone()].matches('>').count();
            let last = stack
                .iter()
                .enumerate()
                .filter(|(_, container)| **container == Container::Quote)
                .take(markers)
                .last();
            stack = &stack[..last.map_or(0, |(index, _)| index + 1)];
        }
        let quotes = stack.iter().filter(|c| **c == Container::Quote).count();
        let end = line.end(text);
        if line.content == usize::MAX {
            line.content = line.marker.map_or_else(
                || skip_prefix(text, line.range.clone(), quotes),
                |marker| {
                    let rest = &text[marker..end];
                    let width = rest.find([' ', '\t']).unwrap_or(rest.len());
                    end - rest[width..].trim_start_matches([' ', '\t']).len()
                },
            );
        }
        line.content = line.content.min(end);
        line.indent = geometry.indent(stack);
        if line.indent == 0.0 {
            line.inset = 0.0;
        }
        line.indent = (line.indent + line.inset).round_to_pixels(ui.pixels_per_point());
    }
    if let Some(line) = lines.iter_mut().find(|line| !line.blank) {
        line.gap = None;
    }
    Outline {
        lines,
        items,
        quotes,
    }
}

impl Outline {
    pub(super) fn space(&mut self, ui: &egui::Ui, shown: &Range<usize>, reveal: &Range<usize>) {
        let row = egui_commonmark::body_row_height(ui);
        let heading = egui::TextStyle::Body.resolve(ui.style()).size * 0.75;
        let first = self
            .lines
            .partition_point(|line| line.range.start < shown.start);
        let last = self
            .lines
            .partition_point(|line| line.range.start <= shown.end);
        for line in &mut self.lines[first..last] {
            if let Some([above, below]) = line.table_row {
                line.above = above;
                line.below = below;
            }
        }
        for index in first + 1..last {
            let Some(gap) = self.lines[index].gap else {
                continue;
            };
            let blanks = self.lines[first..index]
                .iter()
                .rev()
                .take_while(|line| line.blank)
                .count();
            let rows = if gap.always || blanks > 0 { row } else { 0.0 };
            let extra = if gap.heading { heading } else { 0.0 };
            let run = index - blanks..index;
            let touched = self.lines[run.clone()]
                .iter()
                .any(|line| line.touches(reveal));
            if touched || blanks == 0 {
                self.lines[index].above += (rows + extra - blanks as f32 * row).max(0.0);
            } else {
                self.lines[index].above += extra;
                if blanks > 1 {
                    for line in &mut self.lines[run] {
                        line.height = Some(rows / blanks as f32);
                    }
                }
            }
        }
    }

    fn index_at(&self, byte: usize) -> Option<usize> {
        self.lines
            .partition_point(|line| line.range.start <= byte)
            .checked_sub(1)
    }

    pub(super) fn line_at(&self, byte: usize) -> Option<&Line> {
        self.index_at(byte).map(|index| &self.lines[index])
    }

    pub(super) fn line_at_mut(&mut self, byte: usize) -> Option<&mut Line> {
        self.index_at(byte).map(|index| &mut self.lines[index])
    }

    pub(super) fn galley(
        &self,
        ui: &egui::Ui,
        job: LayoutJob,
        shown: &Range<usize>,
    ) -> Arc<Galley> {
        let first = self
            .lines
            .partition_point(|line| line.range.start < shown.start);
        let special: Vec<Line> = self.lines[first..]
            .iter()
            .take_while(|line| line.range.start <= shown.end)
            .map(|line| {
                if line.range.start == shown.end {
                    Line {
                        range: line.range.clone(),
                        above: line.above,
                        ..Line::default()
                    }
                } else {
                    line.clone()
                }
            })
            .filter(|line| !line.is_plain())
            .collect();
        if special.is_empty() {
            return ui.fonts_mut(|fonts| fonts.layout_job(job));
        }

        let mut pieces: Vec<(Range<usize>, Option<&Line>)> = Vec::new();
        let mut position = 0;
        for line in &special {
            if position < line.range.start {
                pieces.push((position..line.range.start - 1, None));
            }
            pieces.push((line.range.start..line.end(&job.text), Some(line)));
            position = line.range.end;
        }
        if position < job.text.len() || job.text.ends_with('\n') {
            pieces.push((position..job.text.len(), None));
        }

        let pixels_per_point = ui.pixels_per_point();
        let galleys: Vec<Arc<Galley>> = pieces
            .iter()
            .map(|(range, line)| {
                let piece = piece(&job, range, *line);
                ui.fonts_mut(|fonts| fonts.layout_job(piece))
            })
            .collect();
        let mut merged = Galley::concat(Arc::new(job), &galleys, pixels_per_point);
        let mut rows = merged.rows.iter_mut();
        let mut down = 0.0;
        merged.rect = egui::Rect::ZERO;
        merged.mesh_bounds = egui::Rect::NOTHING;
        for ((_, line), galley) in pieces.iter().zip(&galleys) {
            let right = line.map_or(0.0, |line| line.indent);
            down += line.map_or(0.0, |line| line.above);
            for row in rows.by_ref().take(galley.rows.len()) {
                row.pos += egui::vec2(right, down);
                row.pos = row.pos.round_to_pixels(pixels_per_point);
                merged.rect |= row.rect();
                merged.mesh_bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
            }
            down += line.map_or(0.0, |line| {
                line.below + (line.min_height - galley.rect.height()).max(0.0)
            });
        }
        if let Some((_, Some(line))) = pieces.last() {
            merged.rect.max.y += line.below;
        }
        Arc::new(merged)
    }
}

fn piece(job: &LayoutJob, range: &Range<usize>, line: Option<&Line>) -> LayoutJob {
    let mut piece = LayoutJob {
        text: job.text[range.clone()].to_owned(),
        sections: Vec::new(),
        wrap: job.wrap.clone(),
        first_row_min_height: job.first_row_min_height,
        break_on_newline: job.break_on_newline,
        halign: job.halign,
        justify: job.justify,
        round_output_to_gui: job.round_output_to_gui,
        keep_trailing_whitespace: job.keep_trailing_whitespace,
    };
    let first = job
        .sections
        .partition_point(|section| section.byte_range.end.0 <= range.start)
        .min(job.sections.len().saturating_sub(1));
    for section in &job.sections[first..] {
        let (start, end) = (section.byte_range.start.0, section.byte_range.end.0);
        if start >= range.end && !piece.sections.is_empty() {
            break;
        }
        let clipped = start.clamp(range.start, range.end)..end.clamp(range.start, range.end);
        piece.sections.push(LayoutSection {
            leading_space: if start >= range.start {
                section.leading_space
            } else {
                0.0
            },
            byte_range: ByteIndex(clipped.start - range.start)
                ..ByteIndex(clipped.end - range.start),
            format: section.format.clone(),
        });
    }
    if let Some(line) = line {
        piece.wrap.max_width = (job.wrap.max_width - line.indent - line.inset).max(1.0);
        if let Some(section) = piece.sections.first_mut() {
            section.leading_space -= line.indent;
        }
        if let Some(height) = line.height {
            for section in &mut piece.sections {
                section.format.line_height = Some(height);
            }
        }
    }
    piece
}
