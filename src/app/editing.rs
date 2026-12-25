use std::ops::Range;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;

use super::tab::Tab;
use crate::i18n::{tr, Lang};

pub(super) fn undo(ctx: &egui::Context, tab: &mut Tab, redo: bool) {
    let current = tab.document.buffer();
    let restored = if redo {
        tab.undo.redo(current)
    } else {
        tab.undo.undo(current)
    }
    .cloned();
    if let Some(text) = restored {
        *tab.document.text_mut() = text;
        tab.cursor = tab.cursor.min(tab.document.text().chars().count());
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(tab.cursor))));
        state.store(ctx, tab.editor_id);
    }
}

pub(super) fn context_menu(response: &egui::Response, tab: &mut Tab, lang: Lang) {
    response.context_menu(|ui| {
        let current = tab.document.buffer();
        for (key, redo, enabled) in [
            ("edit.undo", false, tab.undo.has_undo(current)),
            ("edit.redo", true, tab.undo.has_redo(current)),
        ] {
            if ui
                .add_enabled(enabled, egui::Button::new(tr(lang, key)))
                .clicked()
            {
                undo(ui.ctx(), tab, redo);
                ui.memory_mut(|memory| memory.request_focus(tab.editor_id));
                ui.ctx().request_repaint();
                ui.close();
            }
        }
        ui.separator();
        let selected = TextEditState::load(ui.ctx(), tab.editor_id)
            .and_then(|state| state.cursor.char_range())
            .is_some_and(|range| !range.is_empty());
        for (key, command, enabled) in [
            ("edit.cut", egui::ViewportCommand::RequestCut, selected),
            ("edit.copy", egui::ViewportCommand::RequestCopy, selected),
            ("edit.paste", egui::ViewportCommand::RequestPaste, true),
        ] {
            if ui
                .add_enabled(enabled, egui::Button::new(tr(lang, key)))
                .clicked()
            {
                ui.memory_mut(|memory| memory.request_focus(tab.editor_id));
                ui.ctx().send_viewport_cmd(command);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tr(lang, "edit.select_all")).clicked() {
            let mut state = TextEditState::load(ui.ctx(), tab.editor_id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::select_all_str(tab.document.text())));
            state.store(ui.ctx(), tab.editor_id);
            ui.memory_mut(|memory| memory.request_focus(tab.editor_id));
            ui.ctx().request_repaint();
            ui.close();
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextAction {
    Bold,
    Italic,
    Code,
    Link,
    Heading,
}

pub(super) fn apply(
    ctx: &egui::Context,
    editor_id: egui::Id,
    text: &mut String,
    action: TextAction,
) {
    let Some(mut state) = TextEditState::load(ctx, editor_id) else {
        return;
    };
    let Some(range) = state.cursor.char_range() else {
        return;
    };

    let (a, b) = (range.primary.index.0, range.secondary.index.0);
    let selection = a.min(b)..a.max(b);

    let caret = apply_to_text(text, selection, action);

    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
    state.store(ctx, editor_id);
    ctx.memory_mut(|m| m.request_focus(editor_id));
}

fn apply_to_text(text: &mut String, selection: Range<usize>, action: TextAction) -> usize {
    let byte_start = char_to_byte(text, selection.start.min(selection.end));
    let byte_end = char_to_byte(text, selection.start.max(selection.end));
    let start = text[..byte_start].chars().count();

    if action == TextAction::Heading {
        return cycle_heading(text, byte_start);
    }

    let selected = &text[byte_start..byte_end];
    let (replacement, caret_offset) = match action {
        TextAction::Bold => wrap(selected, "**", "**", "bold"),
        TextAction::Italic => wrap(selected, "*", "*", "italic"),
        TextAction::Code => wrap_code(selected),
        TextAction::Link => {
            let label = if selected.is_empty() {
                "text"
            } else {
                selected
            };
            let link = format!("[{label}](url)");

            let caret = link.chars().count() - "url)".len();
            (link, caret)
        }
        TextAction::Heading => unreachable!("handled above"),
    };

    text.replace_range(byte_start..byte_end, &replacement);
    start + caret_offset
}

fn wrap_code(selected: &str) -> (String, usize) {
    let block = selected.contains('\n');
    let minimum = if block { 3 } else { 1 };
    let opening = selected.len() - selected.trim_start_matches('`').len();
    let runs = |s: &str| s.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    if opening >= minimum {
        let ticks = &selected[..opening];
        if let Some(inner) = selected[opening..].strip_suffix(ticks) {
            let content = if block {
                inner.strip_prefix('\n').and_then(|s| s.strip_suffix('\n'))
            } else if !inner.is_empty() && !inner.starts_with('`') && !inner.ends_with('`') {
                Some(if inner.trim().is_empty() {
                    inner
                } else {
                    inner
                        .strip_prefix(' ')
                        .and_then(|s| s.strip_suffix(' '))
                        .unwrap_or(inner)
                })
            } else {
                None
            };
            if let Some(code) = content.filter(|s| runs(s) < opening) {
                return (code.to_owned(), code.chars().count());
            }
        }
    }
    let ticks = "`".repeat(minimum.max(runs(selected) + 1));
    let pad = if block {
        "\n"
    } else if selected.starts_with('`')
        || selected.ends_with('`')
        || (selected.starts_with(' ') && selected.ends_with(' ') && !selected.trim().is_empty())
    {
        " "
    } else {
        ""
    };
    wrap(
        selected,
        &format!("{ticks}{pad}"),
        &format!("{pad}{ticks}"),
        "code",
    )
}

fn wrap(selected: &str, pre: &str, post: &str, placeholder: &str) -> (String, usize) {
    let already_wrapped = selected.len() >= pre.len() + post.len()
        && selected.starts_with(pre)
        && selected.ends_with(post);

    if selected.is_empty() {
        (format!("{pre}{placeholder}{post}"), pre.chars().count())
    } else if already_wrapped {
        let inner = &selected[pre.len()..selected.len() - post.len()];
        (inner.to_owned(), inner.chars().count())
    } else {
        let wrapped = format!("{pre}{selected}{post}");
        let len = wrapped.chars().count();
        (wrapped, len)
    }
}

fn cycle_heading(text: &mut String, byte_pos: usize) -> usize {
    let line_start = text[..byte_pos].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[byte_pos..]
        .find('\n')
        .map_or(text.len(), |i| byte_pos + i);

    let line = &text[line_start..line_end];
    let hashes = line.chars().take_while(|&c| c == '#').count();
    let marked = hashes <= 6
        && line[hashes..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace);
    let level = if marked { hashes } else { 0 };
    let content = line[level..].trim_start();
    let new_line = if level >= 6 {
        content.to_owned()
    } else {
        format!("{} {content}", "#".repeat(level + 1))
    };

    text.replace_range(line_start..line_end, &new_line);
    text[..line_start].chars().count() + new_line.chars().count()
}

pub(super) fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map_or(s.len(), |(b, _)| b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_inserts_placeholder_for_empty_selection() {
        assert_eq!(wrap("", "**", "**", "bold"), ("**bold**".to_owned(), 2));
    }

    #[test]
    fn wrap_toggles_existing_markup_off() {
        assert_eq!(wrap("**x**", "**", "**", "bold"), ("x".to_owned(), 1));
    }

    #[test]
    fn wrap_counts_caret_in_chars_not_bytes() {
        assert_eq!(wrap("中文", "*", "*", "italic"), ("*中文*".to_owned(), 4));
    }

    #[test]
    fn char_to_byte_handles_multibyte_and_out_of_range() {
        assert_eq!(char_to_byte("a中b", 2), 4);
        assert_eq!(char_to_byte("a中b", 10), 5);
    }

    #[test]
    fn bold_wraps_cjk_selection() {
        let mut text = String::from("前中文後");
        let caret = apply_to_text(&mut text, 1..3, TextAction::Bold);
        assert_eq!(text, "前**中文**後");
        assert_eq!(caret, 7);
    }

    #[test]
    #[expect(clippy::reversed_empty_ranges)]
    fn formatting_clamps_selection() {
        let mut text = String::from("x中y");
        assert_eq!(apply_to_text(&mut text, 4..1, TextAction::Bold), 7);
        assert_eq!(text, "x**中y**");
        let mut text = String::from("中🙂");
        assert_eq!(
            apply_to_text(&mut text, usize::MAX..usize::MAX, TextAction::Bold),
            4
        );
        assert_eq!(text, "中🙂**bold**");
    }

    #[test]
    fn code_delimiters_preserve_embedded_backticks() {
        use pulldown_cmark::{Event, Parser};

        for source in ["a`b", "`字", "a``", "```", " a`b ", "a\n```\nb"] {
            let mut text = source.to_owned();
            let end = apply_to_text(&mut text, 0..source.chars().count(), TextAction::Code);
            assert_eq!(end, text.chars().count());
            let content: String = Parser::new(&text)
                .filter_map(|event| match event {
                    Event::Code(s) | Event::Text(s) => Some(s.into_string()),
                    _ => None,
                })
                .collect();
            assert_eq!(content.trim_end_matches('\n'), source);
            assert!(!Parser::new(&text)
                .any(|event| matches!(event, Event::Text(_)) && !source.contains('\n')));
            let _ = apply_to_text(&mut text, 0..end, TextAction::Code);
            assert_eq!(text, source);
        }
    }

    #[test]
    fn code_uses_fence_for_multiline_selection() {
        let mut text = String::from("a\nb");
        let _ = apply_to_text(&mut text, 0..3, TextAction::Code);
        assert_eq!(text, "```\na\nb\n```");
    }

    #[test]
    fn link_places_caret_on_url() {
        let mut text = String::from("docs");
        let caret = apply_to_text(&mut text, 0..4, TextAction::Link);
        assert_eq!(text, "[docs](url)");
        assert_eq!(&text[caret..], "url)");
    }

    #[test]
    fn heading_cycles_and_wraps_on_last_line_without_newline() {
        let mut text = String::from("first\ntitle");
        let caret = apply_to_text(&mut text, 8..8, TextAction::Heading);
        assert_eq!(text, "first\n# title");
        assert_eq!(caret, text.chars().count());

        let mut six = String::from("###### done");
        let _ = apply_to_text(&mut six, 0..0, TextAction::Heading);
        assert_eq!(six, "done");
    }

    #[test]
    fn heading_keeps_hashes_that_are_not_a_marker() {
        for (source, expected) in [
            ("#hashtag", "# #hashtag"),
            ("####### seven", "# ####### seven"),
            ("##", "### "),
        ] {
            let mut text = String::from(source);
            let _ = apply_to_text(&mut text, 0..0, TextAction::Heading);
            assert_eq!(text, expected);
        }
    }
}
