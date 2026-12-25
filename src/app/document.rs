use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::encoding::Encoding;
use super::paths;

#[derive(Debug, Default)]
pub(super) struct Document {
    text: String,
    saved_text: String,
    path: Option<PathBuf>,
    encoding: Encoding,
    saved_encoding: Encoding,
    crlf: bool,
    recovered_dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DocumentStats {
    pub chars: usize,
    pub lines: usize,
}

impl Document {
    #[must_use]
    pub(super) fn from_text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            crlf: has_only_crlf(&text),
            saved_text: text.clone(),
            text,
            path: None,
            encoding: Encoding::Utf8,
            saved_encoding: Encoding::Utf8,
            recovered_dirty: false,
        }
    }

    pub(super) fn load(path: &Path) -> io::Result<Self> {
        Self::load_with(path, Encoding::Windows1252)
    }

    pub(super) fn load_with(path: &Path, fallback: Encoding) -> io::Result<Self> {
        let (text, encoding) = Encoding::detect(&std::fs::read(path)?, fallback)?;
        Ok(Self::loaded(text, path, encoding))
    }

    pub(super) fn load_session(path: &Path, saved: Encoding) -> io::Result<Self> {
        let bytes = std::fs::read(path)?;
        if encoding_rs::Encoding::for_bom(&bytes).is_none() {
            if let Ok(text) = saved.decode(&bytes) {
                return Ok(Self::loaded(text, path, saved));
            }
        }
        let (text, encoding) = Encoding::detect(&bytes, Encoding::Windows1252)?;
        Ok(Self::loaded(text, path, encoding))
    }

    pub(super) fn load_as(path: &Path, encoding: Encoding) -> io::Result<Self> {
        let text = encoding.decode(&std::fs::read(path)?)?;
        Ok(Self::loaded(text, path, encoding))
    }

    fn loaded(text: String, path: &Path, encoding: Encoding) -> Self {
        Self {
            path: Some(paths::normal(path)),
            encoding,
            saved_encoding: encoding,
            ..Self::from_text(text)
        }
    }

    #[must_use]
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn buffer(&self) -> &String {
        &self.text
    }

    pub(super) fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    #[must_use]
    pub(super) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    #[must_use]
    pub(super) fn is_modified(&self) -> bool {
        self.recovered_dirty || self.text != self.saved_text || self.encoding != self.saved_encoding
    }

    #[must_use]
    pub(super) fn encoding(&self) -> Encoding {
        self.encoding
    }

    pub(super) fn set_encoding(&mut self, encoding: Encoding) {
        self.encoding = encoding;
    }

    #[must_use]
    pub(super) fn display_name(&self, untitled: &str) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| untitled.to_owned(), |n| n.to_string_lossy().into_owned())
    }

    pub(super) fn save_to(&mut self, path: &Path) -> io::Result<()> {
        let bytes = if self.crlf {
            self.encoding
                .encode(&self.text.replace("\r\n", "\n").replace('\n', "\r\n"))?
        } else {
            self.encoding.encode(&self.text)?
        };
        write_atomic(path, &bytes)?;
        self.mark_saved();
        self.path = Some(paths::normal(path));
        Ok(())
    }

    pub(super) fn mark_saved(&mut self) {
        self.saved_text.clone_from(&self.text);
        self.saved_encoding = self.encoding;
        self.recovered_dirty = false;
    }

    pub(super) fn recover(text: String, path: Option<&Path>, encoding: Encoding) -> Self {
        let saved = path.and_then(|p| Self::load_with(p, encoding).ok());
        let saved_encoding = saved.as_ref().map_or(encoding, Self::encoding);
        let crlf = saved
            .as_ref()
            .map_or_else(|| has_only_crlf(&text), |document| document.crlf);
        let saved_text = saved.map(|document| document.text).unwrap_or_default();
        Self {
            text,
            saved_text,
            path: path.map(paths::normal),
            encoding,
            saved_encoding,
            crlf,
            recovered_dirty: true,
        }
    }

    #[must_use]
    pub(super) fn stats(&self) -> DocumentStats {
        DocumentStats {
            chars: self.text.chars().count(),
            lines: self.text.bytes().filter(|&byte| byte == b'\n').count() + 1,
        }
    }
}

fn has_only_crlf(text: &str) -> bool {
    text.contains("\r\n")
        && text
            .split_inclusive('\n')
            .all(|line| !line.ends_with('\n') || line.ends_with("\r\n"))
}

pub(super) fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{file_name}.{}.tmp", std::process::id()));

    let mut file = create_private(&tmp)?;
    let written = file
        .write_all(data)
        .and_then(|()| file.sync_all())
        .and_then(|()| copy_permissions(path, &tmp))
        .and_then(|()| std::fs::rename(&tmp, path));
    drop(file);
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn create_private(path: &Path) -> io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn copy_permissions(from: &Path, to: &Path) -> io::Result<()> {
    match std::fs::metadata(from) {
        Ok(meta) => std::fs::set_permissions(to, meta.permissions()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::physical_bytes;

    #[test]
    fn bom_round_trips() {
        let dir = std::env::temp_dir().join(format!("mde-bom-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("fixture.md");
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            let original = "# \u{4e2d}\u{6587}\r\n\u{1f600}\r\n";
            let bytes = physical_bytes(encoding, original);
            std::fs::write(&path, &bytes).expect("fixture");
            let mut document = Document::load(&path).expect("detect BOM");
            assert_eq!(document.encoding(), encoding);
            assert_eq!(document.text(), original);
            document.save_to(&path).expect("unchanged save");
            assert_eq!(std::fs::read(&path).expect("bytes"), bytes, "{encoding:?}");
            document.text_mut().push_str("edited \u{4e2d}\r\n");
            document.save_to(&path).expect("edited save");
            let expected = physical_bytes(encoding, &format!("{original}edited \u{4e2d}\r\n"));
            assert_eq!(
                std::fs::read(&path).expect("bytes"),
                expected,
                "{encoding:?}"
            );
            assert_eq!(
                Document::load(&path).expect("reload").text(),
                document.text()
            );
            assert!(!document.is_modified());
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn crlf_edit_round_trips() {
        let dir = std::env::temp_dir().join(format!("mde-crlf-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("fixture.md");
        for &encoding in Encoding::ALL {
            let original = "first\r\n\r\nlast\r\n";
            let bytes = physical_bytes(encoding, original);
            std::fs::write(&path, &bytes).expect("fixture");
            let mut document = Document::load_as(&path, encoding).expect("load");
            document.save_to(&path).expect("unchanged save");
            assert_eq!(std::fs::read(&path).expect("bytes"), bytes, "{encoding:?}");
            let ctx = egui::Context::default();
            let id = egui::Id::unique("crlf-widget");
            for events in [
                vec![],
                vec![egui::Event::Text("x".to_owned())],
                vec![egui::Event::Paste("pasted\r\n".to_owned())],
            ] {
                ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.memory_mut(|memory| memory.request_focus(id));
                        egui::TextEdit::multiline(document.text_mut())
                            .id(id)
                            .cursor_at_end(true)
                            .show(ui);
                    },
                )
                .drop_without_applying_deltas();
            }
            let edited = format!("{original}xpasted\r\n");
            assert_eq!(document.text(), edited, "{encoding:?}");
            document.save_to(&path).expect("edited save");
            assert_eq!(
                std::fs::read(&path).expect("bytes"),
                physical_bytes(encoding, &edited),
                "{encoding:?}"
            );
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn mixed_line_endings() {
        let dir = std::env::temp_dir().join(format!("mde-mixed-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("fixture.md");
        for &encoding in Encoding::ALL {
            for original in ["lf\ncrlf\r\nlast\r", "crlf\r\nlf\nlast\r"] {
                let bytes = physical_bytes(encoding, original);
                std::fs::write(&path, &bytes).expect("fixture");
                let mut document = Document::load_as(&path, encoding).expect("load");
                document.save_to(&path).expect("unchanged save");
                assert_eq!(std::fs::read(&path).expect("bytes"), bytes, "{encoding:?}");
                document.text_mut().push_str("\nnew\r\n");
                document.save_to(&path).expect("edited save");
                assert_eq!(
                    std::fs::read(&path).expect("bytes"),
                    physical_bytes(encoding, &format!("{original}\nnew\r\n")),
                    "{encoding:?}"
                );
            }
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[cfg(windows)]
    #[test]
    fn unc_path_display() {
        fn collect(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => texts.push(text.galley.job.text.clone()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, texts);
                    }
                }
                _ => {}
            }
        }
        let path = Path::new(concat!(r"\\?\UNC\server\share\", "\u{4e2d}\u{6587}.md"));
        let mut app = super::super::tests::editor();
        app.tabs[0].document = Document::loaded("text".to_owned(), path, Encoding::Utf8);
        assert_eq!(app.window_title(), "\u{4e2d}\u{6587}.md - mdweave");
        let ctx = egui::Context::default();
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1600.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| app.status_bar(ui),
        );
        let mut texts = Vec::new();
        for shape in &output.shapes {
            collect(&shape.shape, &mut texts);
        }
        output.drop_without_applying_deltas();
        assert!(texts
            .iter()
            .any(|text| text == concat!(r"\\server\share\", "\u{4e2d}\u{6587}.md")));
        assert!(texts.iter().all(|text| !text.contains(r"\\?\")));
    }

    #[test]
    fn loads_boms_before_utf8_and_fallback() {
        let dir = std::env::temp_dir().join(format!("mde-encoding-detect-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("fixture.md");
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            std::fs::write(&path, encoding.encode("文字😀").expect("encode")).expect("fixture");
            let loaded = Document::load_with(&path, Encoding::Big5).expect("load");
            assert_eq!(loaded.encoding(), encoding);
            assert_eq!(loaded.text(), "文字😀");
            assert!(!loaded.is_modified());
        }
        std::fs::write(&path, "文字").expect("utf8");
        assert_eq!(
            Document::load_with(&path, Encoding::Big5)
                .expect("load")
                .encoding(),
            Encoding::Utf8
        );
        std::fs::write(&path, [0x63, 0x61, 0x66, 0xe9]).expect("legacy");
        assert_eq!(Document::load(&path).expect("fallback").text(), "café");
        std::fs::write(&path, [0xff, 0xfe, 0x00]).expect("malformed bom");
        assert!(Document::load(&path).is_err());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn regional_encoding_round_trips() {
        let dir =
            std::env::temp_dir().join(format!("mde-encoding-regional-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("fixture.md");
        for (encoding, text) in [
            (Encoding::Big5, "繁體中文"),
            (Encoding::Gbk, "简体中文"),
            (Encoding::ShiftJis, "日本語"),
            (Encoding::EucKr, "한국어"),
            (Encoding::Windows1252, "café €"),
        ] {
            let mut document = Document::from_text(text);
            document.set_encoding(encoding);
            assert!(document.is_modified());
            document.save_to(&path).expect("save");
            assert!(!document.is_modified());
            let loaded = Document::load_with(&path, encoding).expect("load fallback");
            assert_eq!(loaded.text(), text);
            assert_eq!(loaded.encoding(), encoding);
            assert_eq!(
                Document::load_as(&path, encoding).expect("explicit").text(),
                text
            );
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn unrepresentable_save_preserves_file_path_and_dirty_state() {
        let dir = std::env::temp_dir().join(format!("mde-encoding-no-loss-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("fixture.md");
        std::fs::write(&path, "original").expect("fixture");
        let mut document = Document::load(&path).expect("load");
        *document.text_mut() = "😀".to_owned();
        document.set_encoding(Encoding::Windows1252);
        let destination = dir.join("other.md");
        assert!(document.save_to(&destination).is_err());
        assert!(!destination.exists());
        assert_eq!(document.path(), Some(path.as_path()));
        assert!(document.is_modified());
        assert!(document.save_to(&path).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).expect("unchanged"),
            "original"
        );
        document.set_encoding(Encoding::Utf8);
        document.save_to(&path).expect("utf8 save");
        document.set_encoding(Encoding::Utf8Bom);
        assert!(document.is_modified());
        document.set_encoding(Encoding::Utf8);
        assert!(!document.is_modified());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn modified_tracks_saved_snapshot() {
        let mut doc = Document::from_text("a");
        assert!(!doc.is_modified());
        doc.text_mut().push('b');
        assert!(doc.is_modified());
        doc.mark_saved();
        assert!(!doc.is_modified());
    }

    #[test]
    fn stats_count_chars_and_lines() {
        let doc = Document::from_text("你好 world\nsecond line");
        let stats = doc.stats();
        assert_eq!(stats.chars, 20);
        assert_eq!(stats.lines, 2);
        assert_eq!(Document::from_text("").stats().lines, 1);
        for text in ["a\n", "a\r\n", "\n"] {
            assert_eq!(Document::from_text(text).stats().lines, 2);
        }
    }

    #[test]
    fn write_atomic_refuses_existing_temp_and_keeps_it() {
        let dir = std::env::temp_dir().join(format!("mde-tmp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("doc.md");
        let tmp = dir.join(format!(".doc.md.{}.tmp", std::process::id()));
        std::fs::write(&tmp, "stale").expect("stale temp");
        assert!(write_atomic(&path, b"new").is_err());
        assert_eq!(std::fs::read_to_string(&tmp).expect("kept"), "stale");
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("mde-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("doc.md");

        let mut doc = Document::from_text("# Title\n中文");
        doc.save_to(&path).expect("save");
        assert_eq!(doc.path(), Some(path.as_path()));
        assert!(!doc.is_modified());

        let loaded = Document::load(&path).expect("load");
        assert_eq!(loaded.text(), "# Title\n中文");
        assert_eq!(loaded.display_name("untitled"), "doc.md");

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
