use egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Theme {
    Light,
    Dark,
    SolarizedLight,
    SolarizedDark,
    Nord,
    Dracula,
    GruvboxDark,
    Monokai,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    pub editor_bg: Color32,
    pub editor_fg: Color32,
    pub preview_bg: Color32,
    pub accent: Color32,
    pub status_bg: Color32,
    pub status_fg: Color32,
    pub separator: Color32,
    pub syntax: &'static str,
}

impl Theme {
    pub(crate) const ALL: &'static [Theme] = &[
        Theme::Light,
        Theme::Dark,
        Theme::SolarizedLight,
        Theme::SolarizedDark,
        Theme::Nord,
        Theme::Dracula,
        Theme::GruvboxDark,
        Theme::Monokai,
    ];

    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::SolarizedDark => "Solarized Dark",
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::Monokai => "Monokai",
        }
    }

    fn is_dark(self) -> bool {
        !matches!(self, Self::Light | Self::SolarizedLight)
    }

    #[must_use]
    pub(crate) fn palette(self) -> Palette {
        let [editor_bg, editor_fg, preview_bg, accent, status_bg, status_fg, separator] = match self
        {
            Self::Light => [
                0xffffff, 0x242424, 0xf7f7f7, 0x0067c0, 0xeaeaea, 0x333333, 0xcccccc,
            ],
            Self::Dark => [
                0x1e1e1e, 0xd4d4d4, 0x252526, 0x569cd6, 0x181818, 0xcccccc, 0x454545,
            ],
            Self::SolarizedLight => [
                0xfdf6e3, 0x586e75, 0xeee8d5, 0x268bd2, 0xfdf6e3, 0x586e75, 0x93a1a1,
            ],
            Self::SolarizedDark => [
                0x002b36, 0x93a1a1, 0x073642, 0x268bd2, 0x002b36, 0x93a1a1, 0x586e75,
            ],
            Self::Nord => [
                0x2e3440, 0xd8dee9, 0x3b4252, 0x88c0d0, 0x434c5e, 0xe5e9f0, 0x4c566a,
            ],
            Self::Dracula => [
                0x282a36, 0xf8f8f2, 0x21222c, 0xbd93f9, 0x191a21, 0xf8f8f2, 0x44475a,
            ],
            Self::GruvboxDark => [
                0x282828, 0xebdbb2, 0x32302f, 0x83a598, 0x1d2021, 0xa89984, 0x504945,
            ],
            Self::Monokai => [
                0x272822, 0xf8f8f2, 0x34352f, 0xa6e22e, 0x1e1f1c, 0xf8f8f2, 0x414339,
            ],
        };
        Palette {
            editor_bg: rgb(editor_bg),
            editor_fg: rgb(editor_fg),
            preview_bg: rgb(preview_bg),
            accent: rgb(accent),
            status_bg: rgb(status_bg),
            status_fg: rgb(status_fg),
            separator: rgb(separator),
            syntax: match self {
                Self::Light => "InspiredGitHub",
                Self::SolarizedLight => "Solarized (light)",
                Self::SolarizedDark => "Solarized (dark)",
                Self::Nord | Self::Dracula => "base16-ocean.dark",
                Self::Dark | Self::GruvboxDark | Self::Monokai => "base16-eighties.dark",
            },
        }
    }

    #[must_use]
    pub(crate) fn strong(self) -> Color32 {
        let limit = if self.is_dark() {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        self.palette().editor_fg.lerp_to_gamma(limit, 0.5)
    }

    pub(crate) fn apply(self, ctx: &egui::Context) {
        let p = self.palette();
        let mut visuals = if self.is_dark() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = p.preview_bg;
        visuals.window_fill = p.preview_bg;
        visuals.extreme_bg_color = p.editor_bg;
        visuals.text_edit_bg_color = Some(p.editor_bg);
        visuals.faint_bg_color = p.preview_bg.lerp_to_gamma(p.editor_fg, 0.04);
        visuals.code_bg_color = p.editor_bg;
        visuals.hyperlink_color = p.accent;
        visuals.override_text_color = None;
        visuals.weak_text_color = Some(p.editor_fg.lerp_to_gamma(p.preview_bg, 0.25));
        visuals.window_stroke = egui::Stroke::new(1.0, p.separator);
        visuals.text_cursor.stroke = egui::Stroke::new(2.0, p.accent);
        visuals.selection.bg_fill = match self {
            Self::Light => rgb(0xcce4f7),
            Self::Dark => rgb(0x264f78),
            Self::SolarizedLight => rgb(0xbcd1d4),
            Self::SolarizedDark => rgb(0x10506d),
            Self::Nord => rgb(0x434c5e),
            Self::Dracula => rgb(0x44475a),
            Self::GruvboxDark => rgb(0x504945),
            Self::Monokai => rgb(0x414339),
        };
        visuals.selection.stroke = egui::Stroke::new(1.0, p.editor_fg);
        let (warning, error) = match self {
            Self::Light => (0x895b00, 0xc42b1c),
            Self::Dark => (0xdcdcaa, 0xf48771),
            Self::SolarizedLight | Self::SolarizedDark => (0xb58900, 0xdc322f),
            Self::Nord => (0xebcb8b, 0xbf616a),
            Self::Dracula => (0xffb86c, 0xff5555),
            Self::GruvboxDark => (0xfabd2f, 0xfb4934),
            Self::Monokai => (0xe6db74, 0xf92672),
        };
        visuals.warn_fg_color = rgb(warning);
        visuals.error_fg_color = rgb(error);

        for (widget, fill, border) in [
            (
                &mut visuals.widgets.noninteractive,
                p.preview_bg,
                p.separator,
            ),
            (
                &mut visuals.widgets.inactive,
                p.preview_bg.lerp_to_gamma(p.editor_fg, 0.06),
                p.separator,
            ),
            (
                &mut visuals.widgets.hovered,
                p.preview_bg.lerp_to_gamma(p.accent, 0.18),
                p.accent,
            ),
            (
                &mut visuals.widgets.active,
                p.preview_bg.lerp_to_gamma(p.accent, 0.30),
                p.accent,
            ),
            (
                &mut visuals.widgets.open,
                p.preview_bg.lerp_to_gamma(p.accent, 0.18),
                p.accent,
            ),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = egui::Stroke::new(1.0, border);
            widget.fg_stroke = egui::Stroke::new(1.0, p.editor_fg);
        }
        visuals.widgets.active.fg_stroke.color = self.strong();

        ctx.options_mut(|options| {
            options.sync_window_theme = false;
            options.max_passes = std::num::NonZeroUsize::MIN.saturating_add(2);
        });
        ctx.set_theme(if self.is_dark() {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.set_visuals(visuals);
    }
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_apply_their_palettes_and_replace_previous_visuals() {
        let ctx = egui::Context::default();
        let mut names = std::collections::HashSet::new();
        for &theme in Theme::ALL.iter().rev() {
            assert!(!theme.name().is_empty(), "{theme:?}");
            assert!(names.insert(theme.name()), "{theme:?}");
            let palette = theme.palette();
            assert_ne!(palette.editor_bg, palette.preview_bg, "{theme:?}");
            assert_ne!(palette.status_bg, palette.preview_bg, "{theme:?}");
            assert_ne!(palette.editor_bg, palette.editor_fg, "{theme:?}");
            assert_ne!(palette.status_bg, palette.status_fg, "{theme:?}");
            theme.apply(&ctx);
            let visuals = ctx.style_of(ctx.theme()).visuals.clone();
            assert_eq!(visuals.dark_mode, theme.is_dark());
            assert_eq!(visuals.panel_fill, palette.preview_bg);
            assert_eq!(visuals.extreme_bg_color, palette.editor_bg);
            assert_eq!(visuals.override_text_color, None);
            assert_eq!(visuals.strong_text_color(), theme.strong());
            assert_eq!(visuals.text_color(), palette.editor_fg);
            assert_eq!(visuals.hyperlink_color, palette.accent);
            assert_ne!(visuals.selection.bg_fill, visuals.selection.stroke.color);
            for widget in [
                visuals.widgets.noninteractive,
                visuals.widgets.inactive,
                visuals.widgets.hovered,
                visuals.widgets.active,
            ] {
                assert_ne!(widget.bg_fill, widget.fg_stroke.color);
            }
        }
        assert!(!Theme::Light.is_dark());
        assert!(!Theme::SolarizedLight.is_dark());
        for theme in [
            Theme::Dark,
            Theme::SolarizedDark,
            Theme::Nord,
            Theme::Dracula,
            Theme::GruvboxDark,
            Theme::Monokai,
        ] {
            assert!(theme.is_dark());
        }
    }
}
