use egui::scroll_area::ScrollAreaOutput;
use egui_commonmark::BlockLayout;

pub(super) fn anchors(layout: &BlockLayout) -> Vec<(usize, f32)> {
    let mut points = Vec::with_capacity(layout.blocks.len() + layout.runs.len());
    points.extend(layout.blocks.iter().map(|b| (b.src.start, b.top)));
    points.extend(layout.runs.iter().map(|r| (r.src.start, r.rect.top())));
    points.sort_by_key(|&(byte, _)| byte);
    points
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ScrollOwner {
    #[default]
    None,
    Editor,
    Preview,
}

#[derive(Debug, Default)]
pub(super) struct SyncScroll {
    owner: ScrollOwner,
    editor_ratio: f32,
    preview_ratio: f32,
    pub(super) editor: ScrollMap,
    pub(super) preview: ScrollMap,
    pub(super) resume: Option<Position>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Position {
    ratio: f32,
    byte: Option<f32>,
}

#[derive(Debug, Default)]
pub(super) struct ScrollMap {
    points: Vec<[f32; 2]>,
}

impl ScrollMap {
    pub(super) fn measure(&mut self, geom: PaneGeom, points: impl Iterator<Item = (usize, f32)>) {
        self.points.clear();
        let max = geom.max_offset();
        if max > 0.0 {
            self.points.push([0.0, 0.0]);
            for (byte, y) in points {
                let point = [byte as f32, y / max];
                if self
                    .points
                    .last()
                    .is_some_and(|last| point[0] > last[0] && point[1] >= last[1])
                {
                    self.points.push(point);
                }
            }
        }
    }

    pub(super) fn measure_rows(
        &mut self,
        geom: PaneGeom,
        galley: &egui::Galley,
        rendered: &[(usize, f32)],
        shown: std::ops::Range<usize>,
        shift: f32,
    ) {
        let before = rendered.partition_point(|&(byte, _)| byte < shown.start);
        let after = rendered.partition_point(|&(byte, _)| byte < shown.end);
        let mut chars = galley.text().char_indices();
        let mut start = 0;
        let rows = galley.rows.iter().filter_map(|row| {
            let byte = start;
            let count = row.char_count_including_newline().0;
            if count > 0 {
                if let Some((offset, ch)) = chars.nth(count - 1) {
                    start = offset + ch.len_utf8();
                }
            }
            (row.size.y > 0.0 && shown.contains(&byte)).then_some((byte, row.pos.y))
        });
        self.measure(
            geom,
            rendered[..before]
                .iter()
                .copied()
                .chain(rows)
                .chain(rendered[after..].iter().map(|&(byte, y)| (byte, y + shift)))
                .chain(std::iter::once((galley.text().len(), galley.rect.bottom()))),
        );
    }

    fn interpolate(&self, axis: usize, value: f32) -> Option<f32> {
        let i = self.points.partition_point(|p| p[axis] < value);
        let a = self.points.get(i.checked_sub(1)?)?;
        let b = self.points.get(i)?;
        let t = (value - a[axis]) / (b[axis] - a[axis]);
        Some(egui::lerp(a[1 - axis]..=b[1 - axis], t))
    }

    pub(super) fn ratio(&self, position: Position) -> f32 {
        position
            .byte
            .and_then(|byte| self.interpolate(0, byte))
            .unwrap_or(position.ratio)
            .min(1.0)
    }
}

impl SyncScroll {
    pub(super) fn claim(&mut self, owner: ScrollOwner) {
        self.owner = owner;
    }

    pub(super) fn target(
        &mut self,
        owner: ScrollOwner,
        scrolled: bool,
        target: Option<f32>,
    ) -> Option<f32> {
        if scrolled {
            self.claim(owner);
            return None;
        }
        let map = if owner == ScrollOwner::Preview {
            &self.preview
        } else {
            &self.editor
        };
        self.resume.map(|position| map.ratio(position)).or(target)
    }

    pub(super) fn position(&self) -> Position {
        let (map, ratio) = if self.owner == ScrollOwner::Preview {
            (&self.preview, self.preview_ratio)
        } else {
            (&self.editor, self.editor_ratio)
        };
        Position {
            ratio,
            byte: if ratio >= 1.0 {
                None
            } else {
                map.interpolate(1, ratio)
            },
        }
    }

    pub(super) fn set_editor_ratio(&mut self, ratio: f32) {
        self.editor_ratio = ratio;
    }

    pub(super) fn set_preview_ratio(&mut self, ratio: f32) {
        self.preview_ratio = ratio;
    }

    #[must_use]
    pub(super) fn targets(&self, enabled: bool) -> (Option<f32>, Option<f32>) {
        if !enabled {
            return (None, None);
        }
        match self.owner {
            ScrollOwner::None => (None, None),
            ScrollOwner::Editor => (None, Some(self.preview.ratio(self.position()))),
            ScrollOwner::Preview => (Some(self.editor.ratio(self.position())), None),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PaneGeom {
    content_height: f32,
    viewport_height: f32,
    pub rect: egui::Rect,
}

impl Default for PaneGeom {
    fn default() -> Self {
        Self {
            content_height: 0.0,
            viewport_height: 0.0,
            rect: egui::Rect::NOTHING,
        }
    }
}

impl PaneGeom {
    #[must_use]
    pub(super) fn from_output<R>(out: &ScrollAreaOutput<R>) -> Self {
        Self {
            content_height: out.content_size.y,
            viewport_height: out.inner_rect.height(),
            rect: out.inner_rect,
        }
    }

    #[must_use]
    pub(super) fn max_offset(&self) -> f32 {
        (self.content_height - self.viewport_height).max(0.0)
    }

    #[must_use]
    pub(super) fn offset_for_ratio(&self, ratio: f32) -> f32 {
        ratio * self.max_offset()
    }

    #[must_use]
    pub(super) fn ratio_for_offset(&self, offset: f32) -> f32 {
        let max = self.max_offset();
        if max > 0.0 {
            (offset / max).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[must_use]
pub(super) fn user_scrolled(ui: &egui::Ui, rect: egui::Rect, focused_editor: bool) -> bool {
    ui.input(|input| {
        let pointer_over = input.pointer.hover_pos().is_some_and(|p| rect.contains(p));
        let wheel = input
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::MouseWheel { .. }));
        let pressed = input
            .pointer
            .press_origin()
            .is_some_and(|p| rect.contains(p));
        let drag = pressed && input.pointer.primary_down() && input.pointer.is_moving();
        let keyboard = focused_editor
            && input.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                )
            });
        (pointer_over && wheel) || drag || keyboard
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::float_cmp)]

    use super::*;

    fn geom(content: f32) -> PaneGeom {
        PaneGeom {
            content_height: content,
            viewport_height: 200.0,
            rect: egui::Rect::NOTHING,
        }
    }

    #[test]
    fn ratio_round_trips_through_offset() {
        let g = geom(1000.0);
        assert_eq!(g.max_offset(), 800.0);
        assert_eq!(g.offset_for_ratio(0.5), 400.0);
        assert_eq!(g.ratio_for_offset(400.0), 0.5);
        assert_eq!(g.ratio_for_offset(5000.0), 1.0);
    }

    #[test]
    fn short_content_never_scrolls() {
        let g = geom(100.0);
        assert_eq!(g.max_offset(), 0.0);
        assert_eq!(g.ratio_for_offset(10.0), 0.0);
    }

    #[test]
    fn targets_follow_the_owner() {
        let mut sync = SyncScroll::default();
        sync.set_editor_ratio(0.3);
        sync.set_preview_ratio(0.7);
        assert_eq!(sync.targets(true), (None, None));

        sync.claim(ScrollOwner::Editor);
        assert_eq!(sync.targets(true), (None, Some(0.3)));
        sync.claim(ScrollOwner::Preview);
        assert_eq!(sync.targets(true), (Some(0.7), None));
        assert_eq!(sync.targets(false), (None, None));
    }
}
