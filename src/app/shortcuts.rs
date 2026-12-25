use egui::{Key, KeyboardShortcut, Modifiers};

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const HEADING_MODS: Modifiers = if cfg!(target_os = "macos") {
    CMD_SHIFT
} else {
    CMD
};

pub(super) const NEW: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::N);

pub(super) const CLOSE_TAB: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::W);

pub(super) const NEXT_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::Tab);

pub(super) const PREVIOUS_TAB: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::CTRL.plus(Modifiers::SHIFT), Key::Tab);

pub(super) const OPEN: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::O);

pub(super) const SAVE: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::S);

pub(super) const SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(CMD_SHIFT, Key::S);

pub(super) const UNDO: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Z);

pub(super) const REDO: KeyboardShortcut = KeyboardShortcut::new(CMD_SHIFT, Key::Z);

pub(super) const REDO_ALT: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Y);

pub(super) const MODE_EDIT: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Num1);

pub(super) const MODE_PREVIEW: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Num2);

pub(super) const MODE_SPLIT: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Num3);

pub(super) const MODE_HYBRID: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Num4);

pub(super) const MODE_TOGGLE: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::E);

pub(super) const SYNC_SCROLL: KeyboardShortcut = KeyboardShortcut::new(CMD_SHIFT, Key::L);

pub(super) const BOLD: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::B);

pub(super) const ITALIC: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::I);

pub(super) const CODE: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Backtick);

pub(super) const LINK: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::K);

pub(super) const HEADING: KeyboardShortcut = KeyboardShortcut::new(HEADING_MODS, Key::H);

pub(super) const ZOOM_IN: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Equals);

pub(super) const ZOOM_IN_PLUS: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Plus);

pub(super) const ZOOM_OUT: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Minus);

pub(super) const ZOOM_RESET: KeyboardShortcut = KeyboardShortcut::new(CMD, Key::Num0);

pub(super) const HELP_ROWS: &[(&str, KeyboardShortcut)] = &[
    ("file.new", NEW),
    ("file.close_tab", CLOSE_TAB),
    ("tab.next", NEXT_TAB),
    ("tab.previous", PREVIOUS_TAB),
    ("file.open", OPEN),
    ("file.save", SAVE),
    ("file.save_as", SAVE_AS),
    ("edit.undo", UNDO),
    ("edit.redo", REDO),
    ("view.mode_edit", MODE_EDIT),
    ("view.mode_preview", MODE_PREVIEW),
    ("view.mode_split", MODE_SPLIT),
    ("view.mode_hybrid", MODE_HYBRID),
    ("view.sync_scroll", SYNC_SCROLL),
    ("edit.bold", BOLD),
    ("edit.italic", ITALIC),
    ("edit.heading", HEADING),
    ("edit.code", CODE),
    ("edit.link", LINK),
    ("view.zoom_in", ZOOM_IN),
    ("view.zoom_out", ZOOM_OUT),
    ("view.zoom_reset", ZOOM_RESET),
];

#[must_use]
pub(super) fn label(shortcut: KeyboardShortcut) -> String {
    let mods = shortcut.modifiers;
    let mut out = String::new();
    if mods.command {
        out.push_str(if cfg!(target_os = "macos") {
            "⌘+"
        } else {
            "Ctrl+"
        });
    }
    if mods.ctrl {
        out.push_str("Ctrl+");
    }
    if mods.shift {
        out.push_str("Shift+");
    }
    if mods.alt {
        out.push_str("Alt+");
    }
    out.push_str(match shortcut.logical_key {
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Equals => "=",
        Key::Minus => "-",
        Key::Backtick => "`",
        key => key.symbol_or_name(),
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_render_modifiers_and_keys() {
        let save_as = label(SAVE_AS);
        assert!(save_as.ends_with("Shift+S"), "{save_as}");
        assert!(label(MODE_SPLIT).ends_with('3'));
        assert!(label(CODE).ends_with('`'));
    }
}
