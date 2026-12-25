use egui_commonmark::CommonMarkCache;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{Document, DocumentStats, SyncScroll};

pub(super) struct Tab {
    pub document: Document,
    pub preview_cache: CommonMarkCache,
    pub sync: SyncScroll,
    pub editor_id: egui::Id,
    pub cursor: usize,
    pub undo: egui::util::undoer::Undoer<String>,
    pub last_mode: Option<super::ViewMode>,
    pub focus_editor: bool,
    pub stats: DocumentStats,
    pub ime_composing: bool,
    pub hybrid_measure: super::hybrid_blocks::Measure,
    pub hybrid_scroll: Option<f32>,
    pub hybrid_press: Option<(egui::Pos2, egui::text::CCursorRange)>,
    pub hybrid_reveal: bool,
    pub hybrid_bars: Vec<super::hybrid_blocks::TableBar>,
    pub hybrid_bar_drag: Option<super::hybrid_blocks::BarDrag>,
}

impl Tab {
    pub(super) fn new(document: Document) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let mut undo = egui::util::undoer::Undoer::default();
        undo.add_undo(document.buffer());
        let stats = document.stats();
        Self {
            document,
            preview_cache: CommonMarkCache::default(),
            sync: SyncScroll::default(),
            editor_id: egui::Id::unique("document_editor")
                .with(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            cursor: 0,
            undo,
            last_mode: None,
            focus_editor: true,
            stats,
            ime_composing: false,
            hybrid_measure: super::hybrid_blocks::Measure::default(),
            hybrid_scroll: None,
            hybrid_press: None,
            hybrid_reveal: false,
            hybrid_bars: Vec::new(),
            hybrid_bar_drag: None,
        }
    }
}
