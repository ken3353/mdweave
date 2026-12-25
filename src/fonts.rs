use std::path::PathBuf;
use std::sync::OnceLock;

use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use skrifa::MetadataProvider as _;

const FONT_OVERRIDE_ENV: &str = "MDWEAVE_FONT";

const WINDOWS_BOLD: &[&str] = &["msjhbd.ttc", "segoeuib.ttf", "msyhbd.ttc"];

const BOLD_CANDIDATES: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/Library/Fonts/Arial Bold.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
];

fn windows_fonts(names: &[&str]) -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let dir = std::env::var_os("WINDIR")
        .map_or_else(|| PathBuf::from("C:/Windows"), PathBuf::from)
        .join("Fonts");
    names.iter().map(|name| dir.join(name)).collect()
}

fn metrics(data: &egui::FontData) -> Option<(f32, f32)> {
    let font = skrifa::FontRef::from_index(data.bytes(), data.index).ok()?;
    let metrics = font.metrics(
        skrifa::instance::Size::unscaled(),
        skrifa::instance::LocationRef::default(),
    );
    let em = f32::from(metrics.units_per_em);
    Some((
        metrics.ascent / em,
        (metrics.ascent - metrics.descent + metrics.leading) / em,
    ))
}

fn on_baseline(primary: &egui::FontData, fallback: &egui::FontData) -> Option<egui::FontData> {
    if (fallback.tweak.scale - 1.0).abs() > f32::EPSILON {
        return None;
    }
    let (ascent, height) = metrics(primary)?;
    let (own_ascent, own_height) = metrics(fallback)?;
    let mut data = fallback.clone();
    data.tweak.y_offset_factor = ascent - own_ascent - (height - own_height) / 2.0;
    Some(data)
}

fn bold_id() -> egui::Id {
    egui::Id::unique("system_bold_available")
}

fn system_bold() -> Option<&'static egui::FontData> {
    static BOLD: OnceLock<Option<egui::FontData>> = OnceLock::new();
    BOLD.get_or_init(|| {
        windows_fonts(WINDOWS_BOLD)
            .into_iter()
            .chain(BOLD_CANDIDATES.iter().map(PathBuf::from))
            .find_map(|path| std::fs::read(path).ok())
            .map(egui::FontData::from_owned)
    })
    .as_ref()
}

pub(crate) fn install_bold_family(ctx: &egui::Context) {
    let Some(bold) = system_bold() else {
        return;
    };
    let family = egui::FontFamily::Name("Bold".into());
    ctx.add_font(FontInsert::new(
        "system-bold",
        bold.clone(),
        vec![InsertFontFamily {
            family: family.clone(),
            priority: FontPriority::Highest,
        }],
    ));
    let defaults = egui::FontDefinitions::default();
    for name in &defaults.families[&egui::FontFamily::Proportional] {
        if let Some(data) = defaults.font_data.get(name) {
            ctx.add_font(FontInsert::new(
                &format!("bold-fallback-{name}"),
                on_baseline(bold, data).unwrap_or_else(|| data.as_ref().clone()),
                vec![InsertFontFamily {
                    family: family.clone(),
                    priority: FontPriority::Lowest,
                }],
            ));
        }
    }
    ctx.data_mut(|data| data.insert_temp(bold_id(), true));
}

pub(crate) fn bold_family(ui: &egui::Ui) -> Option<egui::FontFamily> {
    if let egui::FontFamily::Name(name) = &ui.style().text_styles[&egui::TextStyle::Body].family {
        if name.starts_with("editor:") || name.starts_with("reading:") {
            return Some(egui::FontFamily::Name(format!("{name}:bold").into()));
        }
    }
    ui.ctx()
        .data(|data| data.get_temp::<bool>(bold_id()).unwrap_or(false))
        .then(|| egui::FontFamily::Name("Bold".into()))
}

struct SystemFonts {
    db: fontdb::Database,
    names: Vec<String>,
}

fn system_fonts() -> &'static SystemFonts {
    static FONTS: OnceLock<SystemFonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut names: Vec<_> = db
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            .collect();
        names.sort_unstable();
        names.dedup();
        SystemFonts { db, names }
    })
}

pub(crate) fn families() -> &'static [String] {
    &system_fonts().names
}

pub(crate) fn editor_font(ctx: &egui::Context, name: Option<&str>, size: f32) -> egui::FontId {
    let name = name.or(if cfg!(windows) {
        Some("Consolas")
    } else {
        None
    });
    let Some(name) = name else {
        return egui::FontId::monospace(size);
    };
    system_font(ctx, "editor", name, size, &egui::FontFamily::Monospace)
        .unwrap_or_else(|| egui::FontId::monospace(size))
}

pub(crate) fn reading_font(ctx: &egui::Context, size: f32) -> egui::FontId {
    let candidates: &[&str] = if cfg!(windows) {
        &["Segoe UI", "Microsoft JhengHei UI", "Microsoft YaHei UI"]
    } else if cfg!(target_os = "macos") {
        &["Helvetica Neue", "Helvetica"]
    } else {
        &["Noto Sans", "DejaVu Sans"]
    };
    candidates
        .iter()
        .find_map(|name| system_font(ctx, "reading", name, size, &egui::FontFamily::Proportional))
        .unwrap_or_else(|| egui::FontId::proportional(size))
}

fn system_font(
    ctx: &egui::Context,
    prefix: &str,
    name: &str,
    size: f32,
    fallback_family: &egui::FontFamily,
) -> Option<egui::FontId> {
    let key = format!("{prefix}:{name}");
    let family = egui::FontFamily::Name(key.clone().into());
    if !ctx.fonts(|fonts| fonts.definitions().families.contains_key(&family)) {
        let mut fonts = ctx.fonts(|fonts| fonts.definitions().clone());
        let db = &system_fonts().db;
        for (suffix, weight, fallback) in [
            ("", fontdb::Weight::NORMAL, fallback_family.clone()),
            (
                ":bold",
                fontdb::Weight::BOLD,
                egui::FontFamily::Name("Bold".into()),
            ),
        ] {
            let query = |weight| {
                db.query(&fontdb::Query {
                    families: &[fontdb::Family::Name(name)],
                    weight,
                    ..Default::default()
                })
            };
            let id = query(weight).or_else(|| query(fontdb::Weight::NORMAL))?;
            let data = db.with_face_data(id, |bytes, index| {
                let mut data = egui::FontData::from_owned(bytes.to_vec());
                data.index = index;
                data
            })?;
            let key = format!("{key}{suffix}");
            let mut fallback = fonts
                .families
                .get(&fallback)
                .unwrap_or(&fonts.families[fallback_family])
                .clone();
            for name in &mut fallback {
                let aligned = fonts
                    .font_data
                    .get(name.as_str())
                    .and_then(|fallback| on_baseline(&data, fallback));
                if let Some(aligned) = aligned {
                    *name = format!("{key}+{name}");
                    fonts
                        .font_data
                        .insert(name.clone(), std::sync::Arc::new(aligned));
                }
            }
            fallback.insert(0, key.clone());
            fonts
                .font_data
                .insert(key.clone(), std::sync::Arc::new(data));
            fonts
                .families
                .insert(egui::FontFamily::Name(key.into()), fallback);
        }
        ctx.set_fonts(fonts);
    }
    Some(egui::FontId::new(size, family))
}

const WINDOWS_CJK: &[&str] = &[
    "msjh.ttc",
    "NotoSansTC-VF.ttf",
    "msyh.ttc",
    "YuGothR.ttc",
    "malgun.ttf",
];

const CANDIDATES: &[&str] = &[
    "/System/Library/Fonts/PingFang.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/STHeiti Light.ttc",
    "/Library/Fonts/Arial Unicode.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
];

pub(crate) fn install_cjk_fallback(ctx: &egui::Context) {
    let override_path = std::env::var(FONT_OVERRIDE_ENV).ok();
    let paths = override_path
        .into_iter()
        .map(PathBuf::from)
        .chain(windows_fonts(WINDOWS_CJK))
        .chain(CANDIDATES.iter().map(PathBuf::from));

    for path in paths {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let data = egui::FontData::from_owned(bytes);
        let defaults = egui::FontDefinitions::default();
        let primary = |family: &egui::FontFamily| {
            let name = defaults.families.get(family)?.first()?;
            defaults.font_data.get(name).map(std::sync::Arc::as_ref)
        };
        for (family, primary) in [
            (
                egui::FontFamily::Proportional,
                primary(&egui::FontFamily::Proportional),
            ),
            (
                egui::FontFamily::Monospace,
                primary(&egui::FontFamily::Monospace),
            ),
            (egui::FontFamily::Name("Bold".into()), system_bold()),
        ] {
            ctx.add_font(FontInsert::new(
                &format!("system-cjk:{family}"),
                primary
                    .and_then(|primary| on_baseline(primary, &data))
                    .unwrap_or_else(|| data.clone()),
                vec![InsertFontFamily {
                    family,
                    priority: FontPriority::Lowest,
                }],
            ));
        }
        return;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_editor_font() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let expected = if cfg!(windows) {
                super::editor_font(ui.ctx(), Some("Consolas"), 14.0)
            } else {
                egui::FontId::monospace(14.0)
            };
            assert_eq!(super::editor_font(ui.ctx(), None, 14.0), expected);
            assert_eq!(
                super::editor_font(ui.ctx(), Some("missing-mdweave-font"), 14.0),
                egui::FontId::monospace(14.0)
            );
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn fallback_glyphs_share_the_primary_baseline() {
        let ctx = egui::Context::default();
        super::install_cjk_fallback(&ctx);
        super::install_bold_family(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let size = 96.0;
            let named = |name: String| egui::FontFamily::Name(name.into());
            let editor = super::editor_font(ui.ctx(), None, size).family;
            let reading = super::reading_font(ui.ctx(), size).family;
            let mut fonts = ui.fonts(|fonts| fonts.definitions().clone());
            for name in ["system-cjk:Proportional", "system-bold"] {
                if let Some(data) = fonts.font_data.get(name) {
                    let data = data.as_ref().clone().tweak(egui::FontTweak::default());
                    let key = format!("lone:{name}");
                    fonts
                        .font_data
                        .insert(key.clone(), std::sync::Arc::new(data));
                    fonts.families.insert(named(key.clone()), vec![key]);
                }
            }
            let lone = |name: &str| {
                let family = named(format!("lone:{name}"));
                fonts.families.contains_key(&family).then_some(family)
            };
            let (Some(regular), bold) = (lone("system-cjk:Proportional"), lone("system-bold"))
            else {
                return;
            };
            ui.ctx().set_fonts(fonts.clone());
            let rise = |family: &egui::FontFamily| {
                let font = egui::FontId::new(size, family.clone());
                let galley =
                    ui.painter()
                        .layout_no_wrap("H會".to_owned(), font, egui::Color32::WHITE);
                let glyphs = &galley.rows[0].row.glyphs;
                glyphs[0].pos.y - (glyphs[1].pos.y + glyphs[1].uv_rect.offset.y).round()
            };
            let bold = bold
                .filter(|family| {
                    ui.fonts_mut(|fonts| {
                        fonts.has_glyph(&egui::FontId::new(size, family.clone()), '會')
                    })
                })
                .unwrap_or_else(|| regular.clone());
            let mut cases = vec![
                (egui::FontFamily::Proportional, &regular),
                (egui::FontFamily::Monospace, &regular),
                (named("Bold".to_owned()), &bold),
            ];
            for family in [editor, reading] {
                if matches!(family, egui::FontFamily::Name(_)) {
                    cases.push((named(format!("{family}:bold")), &bold));
                    cases.push((family, &regular));
                }
            }
            for (family, alone) in cases {
                let drift = rise(&family) - rise(alone);
                assert!(drift.abs() <= 1.5, "{family} is off by {drift}");
            }
        })
        .drop_without_applying_deltas();
    }
}
