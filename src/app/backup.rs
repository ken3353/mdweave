use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::document::{write_atomic, Document};
use super::encoding::Encoding;

const SESSION_FILE: &str = "session.json";
pub(super) const DEBOUNCE: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Buffer {
    path: Option<PathBuf>,
    dirty_text: Option<String>,
    untitled_text: Option<String>,
    #[serde(default)]
    encoding: Option<Encoding>,
}

impl Buffer {
    fn restore(&self) -> Option<Document> {
        if let Some(text) = &self.dirty_text {
            let encoding = self
                .encoding
                .or_else(|| {
                    self.path
                        .as_deref()
                        .and_then(|path| Document::load(path).ok())
                        .map(|document| document.encoding())
                })
                .unwrap_or_default();
            Some(Document::recover(
                text.clone(),
                self.path.as_deref(),
                encoding,
            ))
        } else if let Some(path) = &self.path {
            self.encoding
                .map_or_else(
                    || Document::load(path),
                    |encoding| Document::load_session(path, encoding),
                )
                .ok()
        } else {
            let mut document = Document::from_text(self.untitled_text.clone().unwrap_or_default());
            document.set_encoding(self.encoding.unwrap_or_default());
            document.mark_saved();
            Some(document)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Session {
    tabs: Vec<Buffer>,
    active_tab: usize,
}

impl Session {
    pub(super) fn capture<'a>(
        documents: impl IntoIterator<Item = &'a Document>,
        active_tab: usize,
    ) -> Self {
        Self {
            tabs: documents
                .into_iter()
                .map(|document| {
                    let modified = document.is_modified();
                    Buffer {
                        path: document.path().map(Path::to_path_buf),
                        dirty_text: modified.then(|| document.text().to_owned()),
                        untitled_text: (document.path().is_none() && !modified)
                            .then(|| document.text().to_owned()),
                        encoding: Some(document.encoding()),
                    }
                })
                .collect(),
            active_tab,
        }
    }

    fn write(&self, directory: &Path) -> io::Result<()> {
        std::fs::create_dir_all(directory)?;
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        write_atomic(&directory.join(SESSION_FILE), &bytes)
    }

    fn read(directory: &Path) -> io::Result<Option<Self>> {
        match std::fs::read(directory.join(SESSION_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub(super) fn restore(&self) -> (Vec<Document>, usize) {
        let mut documents = Vec::new();
        let mut active = 0;
        for (index, buffer) in self.tabs.iter().enumerate() {
            if let Some(document) = buffer.restore() {
                if index <= self.active_tab {
                    active = documents.len();
                }
                documents.push(document);
            }
        }
        (documents, active)
    }
}

pub(super) struct Backups {
    directory: Option<PathBuf>,
    observed: Option<Session>,
    written: Option<Session>,
    changed_at: Instant,
    load_failed: bool,
}

impl Backups {
    pub(super) fn new(directory: Option<PathBuf>) -> Self {
        Self {
            directory,
            observed: None,
            written: None,
            changed_at: Instant::now(),
            load_failed: false,
        }
    }

    pub(super) fn platform() -> Self {
        Self::new(eframe::storage_dir("mdweave").map(|p| p.join("backups")))
    }

    pub(super) fn load(&mut self) -> io::Result<Option<Session>> {
        let Some(directory) = &self.directory else {
            return Ok(None);
        };
        let session = match Session::read(directory) {
            Ok(session) => session,
            Err(err) => {
                let timestamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let preserved = directory.join(format!("session-unreadable-{timestamp}.json"));
                self.load_failed =
                    std::fs::rename(directory.join(SESSION_FILE), &preserved).is_err();
                return Err(io::Error::new(
                    err.kind(),
                    format!("{err} ({})", preserved.display()),
                ));
            }
        };
        self.load_failed = false;
        self.written.clone_from(&session);
        self.observed.clone_from(&session);
        Ok(session)
    }

    pub(super) fn observe(&mut self, session: Session, now: Instant) -> Option<Duration> {
        if self.observed.as_ref() != Some(&session) {
            self.observed = Some(session);
            self.changed_at = now;
        }
        (self.observed != self.written)
            .then(|| DEBOUNCE.saturating_sub(now.saturating_duration_since(self.changed_at)))
    }

    pub(super) fn flush(&mut self, session: Session) -> io::Result<()> {
        self.changed_at = Instant::now();
        if self.load_failed {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Previous backup could not be read or preserved",
            ));
        }
        if self.written.as_ref() == Some(&session) {
            return Ok(());
        }
        let directory = self.directory.as_deref().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Application data directory unavailable",
            )
        })?;
        session.write(directory)?;
        self.observed = Some(session.clone());
        self.written = Some(session);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::physical_bytes;
    use crate::app::Document;

    #[test]
    fn legacy_session_round_trip() {
        let dir = std::env::temp_dir().join(format!("mde-legacy-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("original.md");
        let missing = dir.join("missing.md");
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ] {
            let original = "saved \u{4e2d}\r\n";
            let recovered = "recovered \u{1f600}\r\n";
            let original_bytes = physical_bytes(encoding, original);
            std::fs::write(&path, &original_bytes).expect("fixture");
            let legacy = serde_json::json!({
                "tabs": [
                    {"path": path, "dirty_text": null, "untitled_text": null},
                    {"path": path, "dirty_text": recovered, "untitled_text": null},
                    {"path": null, "dirty_text": null, "untitled_text": "clean scratch\r\n"},
                    {"path": null, "dirty_text": "dirty scratch\r\n", "untitled_text": null},
                    {"path": missing, "dirty_text": "missing scratch\r\n", "untitled_text": null}
                ],
                "active_tab": 3
            });
            std::fs::write(
                dir.join(SESSION_FILE),
                serde_json::to_vec(&legacy).expect("legacy bytes"),
            )
            .expect("old session.json");
            let (mut documents, active) = Session::read(&dir)
                .expect("read old session.json")
                .expect("session")
                .restore();
            assert_eq!(active, 3);
            assert_eq!(documents.len(), 5);
            for (index, (text, expected_encoding, dirty)) in [
                (original, encoding, false),
                (recovered, encoding, true),
                ("clean scratch\r\n", Encoding::Utf8, false),
                ("dirty scratch\r\n", Encoding::Utf8, true),
                ("missing scratch\r\n", Encoding::Utf8, true),
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(documents[index].text(), text);
                assert_eq!(documents[index].encoding(), expected_encoding);
                assert_eq!(documents[index].is_modified(), dirty);
                match index {
                    0 | 1 => assert_eq!(documents[index].path(), Some(path.as_path())),
                    4 => assert_eq!(documents[index].path(), Some(missing.as_path())),
                    _ => assert!(documents[index].path().is_none()),
                }
                let destination = dir.join(format!("restored-{index}.md"));
                documents[index]
                    .save_to(&destination)
                    .expect("save restored");
                assert_eq!(
                    std::fs::read(destination).expect("saved bytes"),
                    physical_bytes(expected_encoding, text),
                    "{encoding:?}, tab {index}"
                );
                assert!(!documents[index].is_modified());
            }
            assert_eq!(
                std::fs::read(&path).expect("original intact"),
                original_bytes
            );
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn legacy_crlf_recovery() {
        let dir = std::env::temp_dir().join(format!("mde-legacy-crlf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("original.md");
        for encoding in [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le] {
            std::fs::write(&path, physical_bytes(encoding, "saved\r\n")).expect("CRLF fixture");
            let legacy = serde_json::json!({
                "tabs": [{"path": path, "dirty_text": "saved\r\nnew\n", "untitled_text": null}],
                "active_tab": 0
            });
            std::fs::write(
                dir.join(SESSION_FILE),
                serde_json::to_vec(&legacy).expect("legacy bytes"),
            )
            .expect("old session.json");
            let mut documents = Session::read(&dir)
                .expect("read")
                .expect("session")
                .restore()
                .0;
            assert_eq!(documents[0].text(), "saved\r\nnew\n");
            assert!(documents[0].is_modified());
            documents[0].save_to(&path).expect("save recovered edits");
            assert_eq!(
                std::fs::read(&path).expect("saved bytes"),
                physical_bytes(encoding, "saved\r\nnew\r\n"),
                "{encoding:?}"
            );
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn clean_session_reopens_reencoded_file() {
        let path = std::env::temp_dir().join(format!("mde-reencoded-{}.md", std::process::id()));
        for (before, after) in [
            (Encoding::Utf8, Encoding::Utf16Le),
            (Encoding::Windows1252, Encoding::Utf8Bom),
            (Encoding::Big5, Encoding::Big5),
        ] {
            std::fs::write(&path, before.encode("hello").unwrap()).unwrap();
            let clean = Document::load_as(&path, before).unwrap();
            let session = Session::capture([&clean], 0);
            std::fs::write(&path, after.encode("hello").unwrap()).unwrap();
            let (documents, _) = session.restore();
            std::fs::remove_file(&path).unwrap();
            assert_eq!(documents.len(), 1);
            assert_eq!(documents[0].text(), "hello");
            assert_eq!(documents[0].encoding(), after);
            assert!(!documents[0].is_modified());
        }
    }

    #[test]
    fn session_encodings() {
        let dir = std::env::temp_dir().join(format!("mde-backup-encoding-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("big5.md");
        let mut clean = Document::from_text("繁體中文");
        clean.set_encoding(Encoding::Big5);
        clean.save_to(&path).expect("save");
        let mut dirty = Document::load_as(&path, Encoding::Big5).expect("load");
        dirty.text_mut().push('😀');
        dirty.set_encoding(Encoding::Utf16Be);
        let mut untitled = Document::from_text("日本語");
        untitled.set_encoding(Encoding::ShiftJis);
        untitled.mark_saved();
        Session::capture([&clean, &dirty, &untitled], 1)
            .write(&dir)
            .expect("backup");
        let restored = Session::read(&dir)
            .expect("read")
            .expect("session")
            .restore()
            .0;
        assert_eq!(restored[0].text(), "繁體中文");
        assert_eq!(restored[0].encoding(), Encoding::Big5);
        assert!(!restored[0].is_modified());
        assert_eq!(restored[1].text(), "繁體中文😀");
        assert_eq!(restored[1].encoding(), Encoding::Utf16Be);
        assert!(restored[1].is_modified());
        assert_eq!(restored[2].text(), "日本語");
        assert_eq!(restored[2].encoding(), Encoding::ShiftJis);
        assert!(!restored[2].is_modified());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn old_sessions_default_to_utf8() {
        let session: Session = serde_json::from_str(r#"{"tabs":[{"path":null,"dirty_text":"recovered","untitled_text":null}],"active_tab":0}"#).expect("legacy session");
        let restored = session.restore().0;
        assert_eq!(restored[0].text(), "recovered");
        assert_eq!(restored[0].encoding(), Encoding::Utf8);
        assert!(restored[0].is_modified());
    }

    #[test]
    fn old_sessions_preserve_boms_for_clean_and_dirty_files() {
        let dir = std::env::temp_dir().join(format!("mde-backup-old-bom-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("bom.md");
        for encoding in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            let mut document = Document::from_text("saved");
            document.set_encoding(encoding);
            document.save_to(&path).expect("save");
            let session: Session = serde_json::from_value(serde_json::json!({
                "tabs": [
                    {"path": path, "dirty_text": null, "untitled_text": null},
                    {"path": path, "dirty_text": "recovered", "untitled_text": null}
                ],
                "active_tab": 0
            }))
            .expect("legacy session");
            let restored = session.restore().0;
            assert_eq!(restored[0].text(), "saved");
            assert_eq!(restored[0].encoding(), encoding);
            assert!(!restored[0].is_modified());
            assert_eq!(restored[1].text(), "recovered");
            assert_eq!(restored[1].encoding(), encoding);
            assert!(restored[1].is_modified());
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn backup_round_trip_preserves_order_paths_and_dirty_buffers() {
        let dir = std::env::temp_dir().join(format!("mde-backup-roundtrip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp directory");
        let path = dir.join("file.md");
        std::fs::write(&path, "saved on disk").expect("fixture");
        let mut file = Document::load(&path).expect("load");
        *file.text_mut() = "unsaved 中文🙂".to_owned();
        let mut untitled = Document::default();
        untitled.text_mut().push_str("scratch");
        let clean = Document::load(&path).expect("clean fixture");
        let session = Session::capture([&file, &untitled, &clean], 1);
        session.write(&dir).expect("backup");
        let restored = Session::read(&dir).expect("restore").expect("session");
        assert_eq!(restored.active_tab, 1);
        let documents = restored.restore().0;
        assert_eq!(documents.len(), 3);
        assert_eq!(documents[0].path(), Some(path.as_path()));
        assert_eq!(documents[0].text(), "unsaved 中文🙂");
        assert!(documents[0].is_modified());
        assert_eq!(documents[1].text(), "scratch");
        assert!(documents[1].is_modified());
        assert!(!documents[2].is_modified());
        assert_eq!(
            std::fs::read_to_string(&path).expect("disk"),
            "saved on disk"
        );
        std::fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn recovery_preserves_empty_dirty_buffer_and_missing_backing_file() {
        let dir = std::env::temp_dir().join(format!("mde-backup-missing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp directory");
        let path = dir.join("missing.md");
        std::fs::write(&path, "before").expect("fixture");
        let mut document = Document::load(&path).expect("load");
        document.text_mut().clear();
        let session = Session::capture([&document], 0);
        std::fs::remove_file(&path).expect("remove fixture");
        let recovered = session.restore().0;
        assert_eq!(recovered[0].path(), Some(path.as_path()));
        assert_eq!(recovered[0].text(), "");
        assert!(recovered[0].is_modified());
        std::fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn saving_or_closing_removes_dirty_text_from_backup() {
        let dir = std::env::temp_dir().join(format!("mde-backup-clean-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp directory");
        let mut document = Document::default();
        document.text_mut().push_str("dirty buffer");
        Session::capture([&document], 0)
            .write(&dir)
            .expect("dirty backup");
        document.save_to(&dir.join("saved.md")).expect("save");
        Session::capture([&document], 0)
            .write(&dir)
            .expect("clean backup");
        let session = Session::read(&dir).expect("read").expect("session");
        assert!(session.tabs[0].dirty_text.is_none());
        Session::capture([], 0).write(&dir).expect("closed backup");
        assert!(Session::read(&dir)
            .expect("read")
            .expect("session")
            .tabs
            .is_empty());
        std::fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn debounce_restarts_on_edit_and_stops_after_flush() {
        let dir = std::env::temp_dir().join(format!("mde-backup-debounce-{}", std::process::id()));
        let mut backups = Backups::new(Some(dir.clone()));
        let mut doc = Document::default();
        let now = Instant::now();
        assert_eq!(
            backups.observe(Session::capture([&doc], 0), now),
            Some(DEBOUNCE)
        );
        doc.text_mut().push('a');
        let edited = now + Duration::from_secs(1);
        assert_eq!(
            backups.observe(Session::capture([&doc], 0), edited),
            Some(DEBOUNCE)
        );
        assert_eq!(
            backups.observe(Session::capture([&doc], 0), edited + DEBOUNCE),
            Some(Duration::ZERO)
        );
        backups.flush(Session::capture([&doc], 0)).expect("flush");
        assert_eq!(
            backups.observe(Session::capture([&doc], 0), edited + DEBOUNCE),
            None
        );
        std::fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn unreadable_session_is_preserved_before_new_backups() {
        let dir = std::env::temp_dir().join(format!("mde-backup-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        std::fs::write(dir.join(SESSION_FILE), b"{broken but recoverable text").expect("fixture");
        let mut backups = Backups::new(Some(dir.clone()));
        assert!(backups.load().is_err());
        backups.flush(Session::capture([], 0)).expect("new session");
        let preserved = std::fs::read_dir(&dir)
            .expect("entries")
            .filter_map(Result::ok)
            .any(|entry| {
                std::fs::read(entry.path())
                    .is_ok_and(|bytes| bytes == b"{broken but recoverable text")
            });
        assert!(
            preserved,
            "a recovery error must not overwrite the only copy"
        );
        std::fs::remove_dir_all(dir).expect("cleanup");
    }
}
