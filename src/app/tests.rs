#![allow(clippy::float_cmp)]

use std::fmt::Write;

use super::*;

pub(super) fn editor() -> MdWeave {
    MdWeave {
        settings: Settings::default(),
        tabs: vec![Tab::new(Document::default())],
        active_tab: 0,
        modal: Modal::None,
        pending: None,
        queued_text_action: None,
        applied_theme: None,
        applied_zoom: 1.0,
        applied_title: String::new(),
        backups: Backups::new(Some(std::env::temp_dir().join(format!(
            "mde-app-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        )))),
    }
}

#[test]
fn new_and_cycle_keep_independent_buffers() {
    let mut app = editor();
    app.tabs[0].document.text_mut().push_str("first");
    let id = app.tabs[0].editor_id;
    app.new_document();
    assert_ne!(id, app.tabs[1].editor_id);
    app.cycle_tab(false);
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.tabs[0].document.text(), "first");
    app.cycle_tab(true);
    assert_eq!(app.active_tab, 1);
}

#[test]
fn dirty_close_guards_the_requested_tab() {
    let mut app = editor();
    let ctx = egui::Context::default();
    app.tabs[0].document.text_mut().push_str("dirty");
    app.new_document();
    app.request(&ctx, PendingAction::CloseTab(0));
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.modal, Modal::UnsavedChanges);
    assert_eq!(app.tabs.len(), 2);
    app.tabs[0].document.mark_saved();
    app.run_pending(&ctx);
    assert_eq!(app.tabs.len(), 1);
    app.close_tab(0);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.active_tab, 0);
}

#[test]
fn shortcuts_after_a_dirty_close_wait_for_the_prompt() {
    let mut app = editor();
    let ctx = egui::Context::default();
    app.tabs[0].document.text_mut().push_str("dirty");
    hybrid_frame(
        &mut app,
        &ctx,
        vec![
            key(egui::Key::W, egui::Modifiers::COMMAND),
            key(egui::Key::N, egui::Modifiers::COMMAND),
        ],
    );
    assert_eq!(app.modal, Modal::UnsavedChanges);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.active_tab, 0);
}

#[test]
fn cancel_close_restores_focus() {
    let mut app = editor();
    app.settings.mode = ViewMode::Edit;
    let ctx = egui::Context::default();
    hybrid_frame(&mut app, &ctx, vec![]);
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text("first".into())]);
    app.new_document();
    hybrid_frame(&mut app, &ctx, vec![]);
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text("second".into())]);
    app.request(&ctx, PendingAction::CloseTab(0));
    assert_eq!(app.modal, Modal::UnsavedChanges);
    pane_frame(&mut app, &ctx, 900.0, vec![]);
    let texts = pane_frame(&mut app, &ctx, 900.0, vec![]);
    let cancel = text(&texts, app.t("dialog.cancel"));
    let point = cancel.pos + cancel.galley.size() / 2.0;
    click(&mut app, &ctx, 900.0, point, egui::PointerButton::Primary);
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text("!".into())]);
    assert_eq!(app.tabs[0].document.text(), "first!");
    assert_eq!(app.tabs[1].document.text(), "second");
}

#[test]
fn reopening_same_path_focuses_existing_dirty_tab() {
    let mut app = editor();
    let path = std::env::temp_dir().join(format!("mde-tabs-{}.md", std::process::id()));
    std::fs::write(&path, "disk").expect("write fixture");
    app.open_path(&path);
    app.tabs[1].document.text_mut().push_str(" dirty");
    app.new_document();
    app.open_path(&path);
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[1].document.text(), "disk dirty");
    std::fs::remove_file(path).expect("cleanup");
}

pub(super) fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn hybrid_frame(app: &mut MdWeave, ctx: &egui::Context, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        events,
        ..egui::RawInput::default()
    };
    ctx.run_ui(input, |ui| {
        let time = ui.input(|i| i.time);
        for tab in &mut app.tabs {
            tab.undo.feed_state(time, tab.document.buffer());
        }
        app.handle_frame_events(ui.ctx());
        app.handle_shortcuts(ui.ctx());
        app.central_area(ui);
        for tab in &mut app.tabs {
            tab.undo.feed_state(time, tab.document.buffer());
        }
    })
    .drop_without_applying_deltas();
}

fn text<'a>(texts: &'a [egui::epaint::TextShape], value: &str) -> &'a egui::epaint::TextShape {
    texts
        .iter()
        .find(|t| t.galley.job.text == value)
        .expect(value)
}

pub(super) fn primary(pos: egui::Pos2, pressed: bool) -> egui::Event {
    button(pos, egui::PointerButton::Primary, pressed)
}

fn button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

pub(in crate::app) fn physical_bytes(encoding: Encoding, text: &str) -> Vec<u8> {
    match encoding {
        Encoding::Utf8Bom => [vec![0xef, 0xbb, 0xbf], text.as_bytes().to_vec()].concat(),
        Encoding::Utf16Le => [
            vec![0xff, 0xfe],
            text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ]
        .concat(),
        Encoding::Utf16Be => [
            vec![0xfe, 0xff],
            text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ]
        .concat(),
        _ => text.as_bytes().to_vec(),
    }
}

fn wheel(x: f32, y: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(x, y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    }
}

fn click(
    app: &mut MdWeave,
    ctx: &egui::Context,
    width: f32,
    pos: egui::Pos2,
    which: egui::PointerButton,
) {
    for pressed in [true, false] {
        pane_frame(
            app,
            ctx,
            width,
            vec![egui::Event::PointerMoved(pos), button(pos, which, pressed)],
        );
    }
}

pub(super) fn texts(shape: &egui::Shape) -> Vec<&egui::epaint::TextShape> {
    match shape {
        egui::Shape::Text(text) => vec![text],
        egui::Shape::Vec(shapes) => shapes.iter().flat_map(texts).collect(),
        _ => Vec::new(),
    }
}

fn take_texts(output: egui::FullOutput) -> Vec<egui::epaint::TextShape> {
    let found = output
        .shapes
        .iter()
        .flat_map(|clipped| texts(&clipped.shape))
        .cloned()
        .collect();
    output.drop_without_applying_deltas();
    found
}

pub(super) fn central_frame(
    app: &mut MdWeave,
    ctx: &egui::Context,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| {
            ui.set_max_size(size);
            app.sync_visuals(ui.ctx());
            app.central_area(ui);
        },
    )
}

fn pane_frame(
    app: &mut MdWeave,
    ctx: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::TextShape> {
    take_texts(pane_output(app, ctx, width, events))
}

fn pane_output(
    app: &mut MdWeave,
    ctx: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| {
            ui.set_max_size(egui::vec2(width, 320.0));
            app.sync_visuals(ui.ctx());
            app.central_area(ui);
            app.show_modal(ui.ctx());
        },
    )
}

fn bar_frame(
    app: &mut MdWeave,
    ctx: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::TextShape> {
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 500.0) / ctx.zoom_factor(),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            app.sync_visuals(ui.ctx());
            if !app.modal.is_none() {
                ui.disable();
            }
            egui::Panel::top("menu_bar").show(ui, |ui| app.menu_bar(ui));
            egui::Panel::top("tab_bar").show(ui, |ui| app.tab_bar(ui));
            egui::Panel::bottom("status_bar").show(ui, |ui| app.status_bar(ui));
            app.show_modal(ui.ctx());
        },
    );
    take_texts(output)
}

fn bar_click(
    app: &mut MdWeave,
    ctx: &egui::Context,
    width: f32,
    point: egui::Pos2,
) -> Vec<egui::epaint::TextShape> {
    for pressed in [true, false] {
        bar_frame(
            app,
            ctx,
            width,
            vec![
                egui::Event::PointerMoved(point),
                button(point, egui::PointerButton::Primary, pressed),
            ],
        );
    }
    bar_frame(app, ctx, width, vec![])
}

fn bar_choose(
    app: &mut MdWeave,
    ctx: &egui::Context,
    width: f32,
    label: &str,
) -> Vec<egui::epaint::TextShape> {
    let texts = bar_frame(app, ctx, width, vec![]);
    let label = text(&texts, label);
    bar_click(app, ctx, width, label.pos + label.galley.size() / 2.0)
}

#[test]
fn closing_other_tabs_stops_at_a_dirty_one() {
    let mut app = editor();
    let ctx = egui::Context::default();
    for text in ["keep", "dirty", "last"] {
        app.add_document(Document::from_text(text));
    }
    app.tabs[2].document.text_mut().push('!');
    app.request(&ctx, PendingAction::CloseTabs(1, 2));
    assert_eq!(app.modal, Modal::UnsavedChanges);
    assert_eq!((app.tabs.len(), app.active_tab), (3, 1));
    app.tabs[1].document.mark_saved();
    app.run_pending(&ctx);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].document.text(), "keep");
}

#[test]
fn tab_menu_closes_every_tab_after_asking_about_unsaved_text() {
    let mut app = editor();
    let ctx = egui::Context::default();
    app.add_document(Document::from_text("dirty"));
    app.new_document();
    app.tabs[1].document.text_mut().push('!');
    let (close_all, discard) = (app.t("tab.close_all"), app.t("dialog.discard"));
    let texts = bar_frame(&mut app, &ctx, 1100.0, vec![]);
    let tab = text(&texts, &format!("*{}", app.t("status.untitled")));
    let point = tab.pos + tab.galley.size() / 2.0;
    for pressed in [true, false] {
        bar_frame(
            &mut app,
            &ctx,
            1100.0,
            vec![
                egui::Event::PointerMoved(point),
                button(point, egui::PointerButton::Secondary, pressed),
            ],
        );
    }
    bar_choose(&mut app, &ctx, 1100.0, close_all);
    assert_eq!(app.modal, Modal::UnsavedChanges);
    assert_eq!((app.tabs.len(), app.active_tab), (2, 0));
    bar_choose(&mut app, &ctx, 1100.0, discard);
    assert!(app.modal.is_none());
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].document.text(), "");
}

#[test]
fn tab_bar_reveals_the_active_tab_and_scrolls_with_the_wheel() {
    let mut app = editor();
    let ctx = egui::Context::default();
    for _ in 0..30 {
        app.new_document();
    }
    app.tabs[30].document.text_mut().push('!');
    let name = format!("*{}", app.t("status.untitled"));
    let mut active = |events| {
        bar_frame(&mut app, &ctx, 600.0, events)
            .iter()
            .find(|text| text.galley.job.text == name)
            .map(|text| text.pos)
    };
    let shown = (0..60)
        .filter_map(|_| active(vec![]))
        .last()
        .expect("revealed");
    active(vec![egui::Event::PointerMoved(shown), wheel(0.0, 40.0)]);
    let scrolled = (0..10).filter_map(|_| active(vec![])).last();
    assert_ne!(scrolled, Some(shown));
}

fn select_encoding(
    app: &mut MdWeave,
    ctx: &egui::Context,
    from_view: bool,
    action: &str,
    encoding: Encoding,
) {
    if from_view {
        bar_choose(app, ctx, 1100.0, app.t("menu.view"));
        bar_choose(app, ctx, 1100.0, app.t("view.encoding"));
    } else {
        let label = app.tabs[app.active_tab].document.encoding().label();
        bar_choose(app, ctx, 1100.0, label);
    }
    bar_choose(app, ctx, 1100.0, app.t(action));
    bar_choose(app, ctx, 1100.0, encoding.label());
}

#[test]
fn encoding_reopen_clicks_confirm_and_cancel_preserves_edits() {
    let path = std::env::temp_dir().join(format!("mdweave-guard-{}.md", std::process::id()));
    let bytes = Encoding::Big5.encode("繁體中文").unwrap();
    std::fs::write(&path, &bytes).unwrap();
    for from_view in [false, true] {
        let mut app = editor();
        app.settings.lang = Some(Lang::En);
        app.open_path(&path);
        app.tabs[app.active_tab]
            .document
            .text_mut()
            .push_str(" unsaved 😀");
        let original = app.tabs[app.active_tab].document.text().to_owned();
        let ctx = egui::Context::default();
        select_encoding(&mut app, &ctx, from_view, "encoding.reopen", Encoding::Big5);
        assert_eq!(app.modal, Modal::UnsavedChanges);
        assert_eq!(app.tabs[app.active_tab].document.text(), original);
        let cancel = app.t("dialog.cancel");
        bar_choose(&mut app, &ctx, 1100.0, cancel);
        assert_eq!(app.modal, Modal::None);
        assert!(app.tabs[app.active_tab].document.is_modified());
        assert_eq!(app.tabs[app.active_tab].document.text(), original);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    std::fs::remove_file(path).unwrap();
}

#[cfg(windows)]
#[test]
fn dropped_verbatim_unicode_path_displays_normally() {
    #[derive(Debug)]
    struct File(std::path::PathBuf);
    impl egui::DroppedFile for File {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|err| err.to_string())
        }
    }
    let path = std::env::temp_dir().join(format!("拖放測試-{}.md", std::process::id()));
    std::fs::write(&path, "中文\r\n").unwrap();
    let mut app = editor();
    let ctx = egui::Context::default();
    ctx.run_ui(
        egui::RawInput {
            dropped_files: vec![std::sync::Arc::new(File(path.canonicalize().unwrap()))],
            ..Default::default()
        },
        |ui| app.handle_frame_events(ui.ctx()),
    )
    .drop_without_applying_deltas();
    assert_eq!(
        app.tabs[app.active_tab].document.path(),
        Some(path.as_path())
    );
    assert!(app
        .window_title()
        .starts_with(&format!("拖放測試-{}.md", std::process::id())));
    let texts = bar_frame(&mut app, &ctx, 1100.0, vec![]);
    text(&texts, &path.display().to_string());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn encoding_save_error_keeps_original_and_stale_temp() {
    let dir = std::env::temp_dir().join(format!("mdweave-save-error-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doc.md");
    let temp = dir.join(format!(".doc.md.{}.tmp", std::process::id()));
    for stale in [false, true] {
        std::fs::write(&path, b"original\r\n").unwrap();
        if stale {
            std::fs::write(&temp, b"keep this temp").unwrap();
        }
        let mut app = editor();
        app.settings.lang = Some(Lang::En);
        app.open_path(&path);
        app.tabs[app.active_tab].document.text_mut().push('😀');
        let ctx = egui::Context::default();
        select_encoding(
            &mut app,
            &ctx,
            false,
            "encoding.save",
            Encoding::Windows1252,
        );
        let Modal::Error(message) = &app.modal else {
            panic!("missing save error dialog")
        };
        assert!(message.contains(app.t("dialog.save_error")));
        let texts = bar_frame(&mut app, &ctx, 1100.0, vec![]);
        assert!(texts
            .iter()
            .any(|t| t.galley.job.text.contains("Text cannot be represented")));
        assert_eq!(std::fs::read(&path).unwrap(), b"original\r\n");
        assert!(app.tabs[app.active_tab].document.is_modified());
        if stale {
            assert_eq!(std::fs::read(&temp).unwrap(), b"keep this temp");
        } else {
            assert!(!temp.exists());
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reopen_big5() {
    let path = std::env::temp_dir().join(format!("mdweave-big5-repair-{}.md", std::process::id()));
    let source = "繁體中文\r\n第二行";
    let bytes = Encoding::Big5.encode(source).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    for from_view in [false, true] {
        let mut app = editor();
        app.settings.lang = Some(Lang::En);
        app.open_path(&path);
        assert_eq!(
            app.tabs[app.active_tab].document.encoding(),
            Encoding::Windows1252
        );
        assert_ne!(app.tabs[app.active_tab].document.text(), source);
        let ctx = egui::Context::default();
        select_encoding(&mut app, &ctx, from_view, "encoding.reopen", Encoding::Big5);
        assert_eq!(app.modal, Modal::None);
        let document = &app.tabs[app.active_tab].document;
        assert_eq!(document.text(), source);
        assert_eq!(document.encoding(), Encoding::Big5);
        assert!(!document.is_modified());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn status_encoding_clicks_do_not_change_other_controls() {
    let path = std::env::temp_dir().join(format!(
        "mdweave-{}-{}中文.md",
        std::process::id(),
        "long".repeat(24)
    ));
    std::fs::write(&path, "file").unwrap();
    for (width, zoom) in [(1100.0, 1.0), (700.0, 1.0), (600.0, 2.5)] {
        let mut app = editor();
        app.settings.lang = Some(Lang::En);
        app.settings.zoom = zoom;
        app.open_path(&path);
        let ctx = egui::Context::default();
        bar_frame(&mut app, &ctx, width, vec![]);
        let texts = bar_frame(&mut app, &ctx, width, vec![]);
        let encoding = text(&texts, "UTF-8");
        assert!(encoding.pos.x >= 0.0 && encoding.pos.x + encoding.galley.size().x <= width);
        let point = encoding.pos + encoding.galley.size() / 2.0;
        let sync = app.settings.sync_scroll;
        let zoom = app.settings.zoom;
        let texts = bar_click(&mut app, &ctx, width, point);
        text(&texts, app.t("encoding.reopen"));
        assert_eq!(app.settings.sync_scroll, sync);
        assert_eq!(app.settings.zoom, zoom);
        assert_eq!(app.settings.mode, ViewMode::Split);
        assert_eq!(app.modal, Modal::None);
    }
    std::fs::remove_file(path).unwrap();
}

fn editor_menu(app: &mut MdWeave, ctx: &egui::Context) -> Vec<egui::epaint::TextShape> {
    let texts = pane_frame(app, ctx, 900.0, vec![]);
    let shape = text(&texts, app.tabs[app.active_tab].document.text());
    let point = shape.pos + egui::vec2(160.0, 70.0);
    click(app, ctx, 900.0, point, egui::PointerButton::Secondary);
    pane_frame(app, ctx, 900.0, vec![])
}

fn editor_menu_choice(app: &mut MdWeave, ctx: &egui::Context, key: &str) -> egui::FullOutput {
    let texts = pane_frame(app, ctx, 900.0, vec![]);
    let shape = text(&texts, app.t(key));
    let point = shape.pos + shape.galley.size() / 2.0;
    pane_frame(
        app,
        ctx,
        900.0,
        vec![
            egui::Event::PointerMoved(point),
            button(point, egui::PointerButton::Primary, true),
        ],
    );
    pane_output(
        app,
        ctx,
        900.0,
        vec![button(point, egui::PointerButton::Primary, false)],
    )
}

#[test]
fn editor_context_menu_preserves_selection_and_selects_all() {
    for mode in [ViewMode::Edit, ViewMode::Split, ViewMode::Hybrid] {
        let mut app = editor();
        app.settings.mode = mode;
        let source = "前中文🙂後\r\nsecond line";
        app.tabs[0] = Tab::new(Document::from_text(source));
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx, 900.0, vec![]);
        let id = app.tabs[0].editor_id;
        let selection =
            egui::text::CCursorRange::two(egui::text::CCursor::new(1), egui::text::CCursor::new(4));
        let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap();
        state.cursor.set_char_range(Some(selection));
        state.store(&ctx, id);
        let texts = editor_menu(&mut app, &ctx);
        assert_eq!(
            egui::text_edit::TextEditState::load(&ctx, id)
                .unwrap()
                .cursor
                .char_range(),
            Some(selection)
        );
        let mut previous_y = 0.0;
        for key in [
            "edit.undo",
            "edit.redo",
            "edit.cut",
            "edit.copy",
            "edit.paste",
            "edit.select_all",
        ] {
            let shape = text(&texts, app.t(key));
            assert!(shape.pos.y > previous_y);
            previous_y = shape.pos.y;
        }
        let shape = text(&texts, app.t("edit.select_all"));
        click(
            &mut app,
            &ctx,
            900.0,
            shape.pos + shape.galley.size() / 2.0,
            egui::PointerButton::Primary,
        );
        let range = egui::text_edit::TextEditState::load(&ctx, id)
            .unwrap()
            .cursor
            .char_range()
            .unwrap();
        assert_eq!(
            range.as_sorted_char_range(),
            0.into()..source.chars().count().into()
        );
        assert_eq!(app.tabs[0].document.text(), source);
        assert!(ctx.memory(|memory| memory.has_focus(id)));
    }
}

#[test]
fn editor_context_menu_clipboard_and_history() {
    for mode in [ViewMode::Edit, ViewMode::Split, ViewMode::Hybrid] {
        let mut app = editor();
        app.settings.mode = mode;
        let source = "前中文🙂後";
        app.tabs[0] = Tab::new(Document::from_text(source));
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx, 900.0, vec![]);
        let id = app.tabs[0].editor_id;
        let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(1),
                egui::text::CCursor::new(4),
            )));
        state.store(&ctx, id);
        for (key, event) in [
            ("edit.copy", egui::Event::Copy),
            ("edit.cut", egui::Event::Cut),
        ] {
            editor_menu(&mut app, &ctx);
            let output = editor_menu_choice(&mut app, &ctx, key);
            assert!(
                output
                    .viewport_output
                    .values()
                    .any(|viewport| viewport.commands.iter().any(|command| matches!(
                        (key, command),
                        ("edit.copy", egui::ViewportCommand::RequestCopy)
                            | ("edit.cut", egui::ViewportCommand::RequestCut)
                    ))),
                "{mode:?} {key}"
            );
            output.drop_without_applying_deltas();
            assert!(ctx.memory(|memory| memory.has_focus(id)));
            let output = pane_output(&mut app, &ctx, 900.0, vec![event]);
            assert!(output.platform_output.commands.iter().any(
                |command| matches!(command, egui::OutputCommand::CopyText(text) if text == "中文🙂")
            ));
            output.drop_without_applying_deltas();
            assert_eq!(
                app.tabs[0].document.text(),
                if key == "edit.copy" { source } else { "前後" }
            );
        }
        assert!(app.tabs[0].document.is_modified());
        for (key, expected) in [("edit.undo", source), ("edit.redo", "前後")] {
            editor_menu(&mut app, &ctx);
            editor_menu_choice(&mut app, &ctx, key).drop_without_applying_deltas();
            assert_eq!(app.tabs[0].document.text(), expected);
        }
        editor_menu(&mut app, &ctx);
        let output = editor_menu_choice(&mut app, &ctx, "edit.paste");
        assert!(output.viewport_output.values().any(|viewport| viewport
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::RequestPaste))));
        output.drop_without_applying_deltas();
        pane_frame(
            &mut app,
            &ctx,
            900.0,
            vec![egui::Event::Paste("貼上🙂\r\n".into())],
        );
        assert_eq!(app.tabs[0].document.text(), "前貼上🙂\r\n後");
    }
}

#[test]
fn editor_context_menu_disables_empty_selection_and_history() {
    for mode in [ViewMode::Edit, ViewMode::Split, ViewMode::Hybrid] {
        let mut app = editor();
        app.settings.mode = mode;
        app.tabs[0] = Tab::new(Document::from_text("unchanged"));
        let ctx = egui::Context::default();
        for key in ["edit.undo", "edit.redo", "edit.cut", "edit.copy"] {
            editor_menu(&mut app, &ctx);
            let output = editor_menu_choice(&mut app, &ctx, key);
            assert!(output
                .viewport_output
                .values()
                .all(|viewport| viewport.commands.iter().all(|command| !matches!(
                    command,
                    egui::ViewportCommand::RequestCut | egui::ViewportCommand::RequestCopy
                ))));
            output.drop_without_applying_deltas();
            assert_eq!(app.tabs[0].document.text(), "unchanged");
            assert!(!app.tabs[0].document.is_modified());
        }
    }
}

#[test]
fn editor_context_menu_keeps_ime_composition() {
    for mode in [ViewMode::Edit, ViewMode::Split, ViewMode::Hybrid] {
        let mut app = editor();
        app.settings.mode = mode;
        app.tabs[0] = Tab::new(Document::from_text("前後"));
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx, 900.0, vec![]);
        let id = app.tabs[0].editor_id;
        let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(1),
            )));
        state.store(&ctx, id);
        pane_frame(
            &mut app,
            &ctx,
            900.0,
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "注音".into(),
                active_range_chars: Some(0..2),
            })],
        );
        assert_eq!(app.tabs[0].document.text(), "前注音後");
        editor_menu(&mut app, &ctx);
        pane_frame(
            &mut app,
            &ctx,
            900.0,
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: String::new(),
                active_range_chars: None,
            })],
        );
        assert_eq!(app.tabs[0].document.text(), "前後");
        pane_frame(
            &mut app,
            &ctx,
            900.0,
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "注音".into(),
                active_range_chars: Some(0..2),
            })],
        );
        pane_frame(
            &mut app,
            &ctx,
            900.0,
            vec![egui::Event::Ime(egui::ImeEvent::Commit("中文".into()))],
        );
        assert_eq!(app.tabs[0].document.text(), "前中文後");
        assert!(ctx.memory(|memory| memory.has_focus(id)));
    }
}

#[test]
fn gutter_wraps_and_zooms() {
    let source = format!("{}\r\n\n# 最後\n", "long words 中🙂 ".repeat(12));
    for (mode, zoom) in [ViewMode::Edit, ViewMode::Split, ViewMode::Hybrid]
        .into_iter()
        .flat_map(|mode| [0.5, 1.0, 2.5].map(|zoom| (mode, zoom)))
    {
        let mut app = editor();
        app.settings.mode = mode;
        app.settings.zoom = zoom;
        app.tabs[0].document = Document::from_text(&source);
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx, 600.0, vec![]);
        let texts = pane_frame(&mut app, &ctx, 600.0, vec![]);
        let edit = text(&texts, &source);
        assert!(edit.galley.rows.len() > 4, "long source must wrap");
        if mode != ViewMode::Hybrid {
            for section in &edit.galley.job.sections {
                assert_eq!(
                    section.format.line_height,
                    Some(section.format.font_id.size * 1.5)
                );
            }
        }
        let mut line = 1;
        let mut first_row = true;
        for row in &edit.galley.rows {
            if first_row && mode != ViewMode::Hybrid {
                let label = text(&texts, &line.to_string());
                let expected_y = edit.pos.y + row.rect().center().y;
                assert!((label.pos.y + label.galley.size().y / 2.0 - expected_y).abs() <= 1.0);
                assert!(label.pos.x + label.galley.size().x < edit.pos.x);
            }
            first_row = row.ends_with_newline;
            line += usize::from(row.ends_with_newline);
        }
        assert_eq!(line, 4);
        assert_eq!(app.tabs[0].document.text(), source);
    }
}

#[test]
fn fixed_wrap_survives_resize() {
    let mut app = editor();
    app.settings = serde_json::from_str(r#"{"mode":"Edit","wrap_column":72}"#).unwrap();
    let source = "word ".repeat(100);
    app.tabs[0].document = Document::from_text(&source);
    let ctx = egui::Context::default();
    let wide = pane_frame(&mut app, &ctx, 900.0, vec![]);
    let narrow = pane_frame(&mut app, &ctx, 300.0, vec![]);
    let galley = |texts: &[egui::epaint::TextShape]| text(texts, &source).galley.clone();
    let fixed = galley(&wide);
    assert!((fixed.job.wrap.max_width - galley(&narrow).job.wrap.max_width).abs() < 0.1);
    app.settings.word_wrap = false;
    let unwrapped = pane_frame(&mut app, &ctx, 300.0, vec![]);
    assert!(galley(&unwrapped).job.wrap.max_width.is_infinite());
    assert_eq!(galley(&unwrapped).rows.len(), 1);
    app.settings.word_wrap = true;
    let restored = pane_frame(&mut app, &ctx, 300.0, vec![]);
    assert_eq!(galley(&restored).rows.len(), fixed.rows.len());
}

#[test]
fn ruler_drag_and_reset() {
    let mut app = editor();
    app.settings.mode = ViewMode::Edit;
    app.tabs[0].document = Document::from_text("word ".repeat(100));
    let ctx = egui::Context::default();
    let source = app.tabs[0].document.text().to_owned();
    let initial = pane_frame(&mut app, &ctx, 600.0, vec![]);
    let edit = text(&initial, &source);
    let zero = text(&initial, "0");
    let font =
        crate::fonts::editor_font(&ctx, app.settings.font.as_deref(), app.settings.font_size);
    let unit = ctx.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
    let start = egui::pos2(edit.pos.x + 20.0 * unit, zero.pos.y + 4.0);
    let end = egui::pos2(edit.pos.x + 42.0 * unit, start.y);
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![egui::Event::PointerMoved(start)],
    );
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![button(start, egui::PointerButton::Primary, true)],
    );
    pane_frame(&mut app, &ctx, 600.0, vec![egui::Event::PointerMoved(end)]);
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![button(end, egui::PointerButton::Primary, false)],
    );
    assert_eq!(app.settings.wrap_column, Some(42));
    let fixed = pane_frame(&mut app, &ctx, 600.0, vec![]);
    let fixed = text(&fixed, &source);

    assert!(
        (fixed.galley.job.wrap.max_width - 42.0 * unit).abs() <= 1.0,
        "actual {}, character width {unit}, column {:?}",
        fixed.galley.job.wrap.max_width,
        app.settings.wrap_column
    );

    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![button(end, egui::PointerButton::Secondary, true)],
    );
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![button(end, egui::PointerButton::Secondary, false)],
    );
    let menu = pane_frame(&mut app, &ctx, 600.0, vec![]);
    let reset = menu
        .iter()
        .find(|t| t.galley.job.text == app.t("view.wrap_auto"))
        .expect("ruler reset menu item");
    let point = reset.pos + reset.galley.size() / 2.0;
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![egui::Event::PointerMoved(point)],
    );
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![button(point, egui::PointerButton::Primary, true)],
    );
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![button(point, egui::PointerButton::Primary, false)],
    );
    assert_eq!(app.settings.wrap_column, None);
    let automatic = pane_frame(&mut app, &ctx, 600.0, vec![]);
    let automatic = text(&automatic, &source);
    assert!(automatic.galley.job.wrap.max_width > 42.0 * unit);
    assert_eq!(app.tabs[0].document.text(), source);
}

#[test]
fn hide_editor_chrome() {
    let mut app = editor();
    app.settings.mode = ViewMode::Edit;
    app.settings.line_numbers = false;
    app.settings.ruler = false;
    app.settings.wrap_column = Some(30);
    let source = "word ".repeat(100);
    app.tabs[0].document = Document::from_text(&source);
    let ctx = egui::Context::default();
    let texts = pane_frame(&mut app, &ctx, 600.0, vec![]);
    assert!(!texts
        .iter()
        .any(|t| matches!(t.galley.job.text.as_str(), "0" | "1")));
    let edit = text(&texts, &source);
    assert!(edit.galley.rows.len() > 1);
    assert!(edit.galley.job.wrap.max_width < 300.0);
}

#[test]
fn auto_wrap_and_disabled_ruler() {
    let mut app = editor();
    app.settings.mode = ViewMode::Edit;
    let source = "word ".repeat(100);
    app.tabs[0].document = Document::from_text(&source);
    let ctx = egui::Context::default();
    let wide = pane_frame(&mut app, &ctx, 800.0, vec![]);
    let narrow = pane_frame(&mut app, &ctx, 300.0, vec![]);
    let width = |texts: &[egui::epaint::TextShape]| text(texts, &source).galley.job.wrap.max_width;
    assert!(width(&wide) > width(&narrow) + 400.0);
    app.settings.word_wrap = false;
    app.settings.wrap_column = Some(72);
    let zero = text(&narrow, "0");
    let point = zero.pos + egui::vec2(100.0, 4.0);
    pane_frame(
        &mut app,
        &ctx,
        300.0,
        vec![egui::Event::PointerMoved(point)],
    );
    for pressed in [true, false] {
        pane_frame(
            &mut app,
            &ctx,
            300.0,
            vec![button(point, egui::PointerButton::Primary, pressed)],
        );
    }
    assert_eq!(app.settings.wrap_column, Some(72));
    let texts = pane_frame(&mut app, &ctx, 300.0, vec![]);
    assert!(width(&texts).is_infinite());
}

#[test]
fn gutter_and_ruler_scroll() {
    let mut app = editor();
    app.settings.mode = ViewMode::Edit;
    app.settings.wrap_column = Some(72);
    let mut source = String::new();
    for n in 1..=40 {
        writeln!(source, "line {n}: {}", "word ".repeat(20)).unwrap();
    }
    app.tabs[0].document = Document::from_text(&source);
    let ctx = egui::Context::default();
    pane_frame(&mut app, &ctx, 300.0, vec![]);
    let before = pane_frame(&mut app, &ctx, 300.0, vec![]);
    let edit = text(&before, &source);
    let origin = edit.pos;
    let one = text(&before, "1");
    let gutter_right = one.pos.x + one.galley.size().x;
    pane_frame(
        &mut app,
        &ctx,
        300.0,
        vec![egui::Event::PointerMoved(origin + egui::vec2(100.0, 60.0))],
    );
    pane_frame(&mut app, &ctx, 300.0, vec![wheel(-120.0, -120.0)]);
    for _ in 0..6 {
        pane_frame(&mut app, &ctx, 300.0, vec![]);
    }
    let after = pane_frame(&mut app, &ctx, 300.0, vec![]);
    let edit = text(&after, &source);
    assert!(edit.pos.x < origin.x - 10.0, "text scrolls horizontally");
    assert!(edit.pos.y < origin.y - 10.0, "text scrolls vertically");
    let labels: Vec<_> = after
        .iter()
        .filter(|t| {
            (t.pos.x + t.galley.size().x - gutter_right).abs() < 1.0
                && t.pos.y > origin.y - 5.0
                && t.galley.job.text.parse::<usize>().is_ok()
        })
        .collect();
    assert!(!labels.is_empty());
    assert!(labels[0].galley.job.text.parse::<usize>().unwrap() > 1);
    let mut line = 1;
    let mut first = true;
    for row in &edit.galley.rows {
        if first {
            if let Some(label) = labels
                .iter()
                .find(|t| t.galley.job.text == line.to_string())
            {
                let expected = edit.pos.y + row.rect().center().y;
                assert!((label.pos.y + label.galley.size().y / 2.0 - expected).abs() <= 1.0);
            }
        }
        first = row.ends_with_newline;
        line += usize::from(row.ends_with_newline);
    }
    let tick = after
        .iter()
        .find(|t| t.galley.job.text == "20" && t.pos.y < origin.y)
        .unwrap();
    let font =
        crate::fonts::editor_font(&ctx, app.settings.font.as_deref(), app.settings.font_size);
    let char_width = ctx.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
    assert!(
        (tick.pos.x + tick.galley.size().x / 2.0 - edit.pos.x - 20.0 * char_width).abs() <= 1.0
    );
}

#[test]
fn ruler_drag_does_not_drift() {
    let mut app = editor();
    app.settings.mode = ViewMode::Edit;
    app.settings.wrap_column = Some(200);
    let source = "word ".repeat(1000);
    app.tabs[0].document = Document::from_text(&source);
    let ctx = egui::Context::default();
    pane_frame(&mut app, &ctx, 300.0, vec![]);
    pane_frame(
        &mut app,
        &ctx,
        300.0,
        vec![egui::Event::PointerMoved(egui::pos2(150.0, 100.0))],
    );
    pane_frame(&mut app, &ctx, 300.0, vec![wheel(-1200.0, 0.0)]);
    for _ in 0..12 {
        pane_frame(&mut app, &ctx, 300.0, vec![]);
    }
    let texts = pane_frame(&mut app, &ctx, 300.0, vec![]);
    let edit = text(&texts, &source);
    assert!(edit.pos.x < -500.0, "fixture must be scrolled horizontally");
    let tick = texts
        .iter()
        .find(|t| t.pos.y < edit.pos.y - 5.0 && t.galley.job.text.parse::<usize>().is_ok())
        .unwrap();
    let start = egui::pos2(180.0, tick.pos.y + 4.0);
    let end = start - egui::vec2(40.0, 0.0);
    pane_frame(
        &mut app,
        &ctx,
        300.0,
        vec![egui::Event::PointerMoved(start)],
    );
    pane_frame(
        &mut app,
        &ctx,
        300.0,
        vec![button(start, egui::PointerButton::Primary, true)],
    );
    pane_frame(&mut app, &ctx, 300.0, vec![egui::Event::PointerMoved(end)]);
    let column = app.settings.wrap_column;
    assert!(
        column.unwrap() < 200,
        "column {column:?}, source {:?}, tick {:?}, drag {start:?} -> {end:?}",
        edit.pos,
        tick.pos
    );
    for _ in 0..12 {
        pane_frame(&mut app, &ctx, 300.0, vec![]);
    }
    assert_eq!(
        app.settings.wrap_column, column,
        "a stationary pointer must keep its column"
    );
    pane_frame(
        &mut app,
        &ctx,
        300.0,
        vec![button(end, egui::PointerButton::Primary, false)],
    );
}

#[test]
fn editor_font() {
    let names = crate::fonts::families();
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
    let Some(name) = names
        .iter()
        .find(|name| name.as_str() == "Consolas")
        .or(names.first())
    else {
        return;
    };
    let source = "plain **bold** `code`\nlast";
    for mode in [ViewMode::Edit, ViewMode::Split, ViewMode::Hybrid] {
        let mut app = editor();
        app.settings.mode = mode;
        app.settings.font = Some(name.clone());
        app.settings.font_size = 22.0;
        app.tabs[0].document = Document::from_text(source);
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx, 900.0, vec![]);
        let texts = pane_frame(&mut app, &ctx, 900.0, vec![]);
        let family = format!("editor:{name}");
        let hybrid = mode == ViewMode::Hybrid;
        let values: &[&str] = if hybrid {
            &[source]
        } else {
            &[source, "1", "0"]
        };
        for value in values {
            let text = text(&texts, value);
            for section in &text.galley.job.sections {
                if section.format.font_id.size < 1.0 {
                    continue;
                }
                let piece =
                    &text.galley.job.text[section.byte_range.start.0..section.byte_range.end.0];
                let code = hybrid && piece == "code";
                let prose_size = super::panes::preview_font_size(22.0);
                let size = if text.galley.job.text == "0" {
                    22.0 * 10.0 / 14.0
                } else if hybrid && !code {
                    prose_size
                } else {
                    22.0
                };
                assert!(
                    (section.format.font_id.size - size).abs() < 0.01,
                    "{mode:?} {piece:?}: {} != {size}",
                    section.format.font_id.size
                );
                match &section.format.font_id.family {
                    egui::FontFamily::Name(actual) if hybrid && !code => {
                        assert!(
                            actual.starts_with("reading:"),
                            "{mode:?} {piece:?}: {actual}"
                        );
                    }
                    egui::FontFamily::Proportional if hybrid && !code => {}
                    egui::FontFamily::Name(actual) => {
                        assert!(
                            actual.as_ref() == family
                                || actual.as_ref() == format!("{family}:bold"),
                            "{mode:?} {piece:?}: {actual}"
                        );
                    }
                    other => panic!("selected font not applied: {mode:?} {piece:?} {other:?}"),
                }
            }
        }
        if !hybrid {
            app.settings.font = None;
            app.settings.font_size = 16.0;
            let reset = pane_frame(&mut app, &ctx, 900.0, vec![]);
            let gutter = text(&reset, "1");
            assert_eq!(
                gutter.galley.job.sections[0].format.font_id,
                crate::fonts::editor_font(&ctx, None, 16.0)
            );
        }
    }
}

#[test]
fn proportional_gutter_fits_all_digits() {
    let names = crate::fonts::families();
    let Some(name) = names
        .iter()
        .find(|name| name.as_str() == "Candara")
        .or(names.first())
    else {
        return;
    };
    let ctx = egui::Context::default();
    ctx.run_ui(egui::RawInput::default(), |ui| {
        let font = crate::fonts::editor_font(&ctx, Some(name), 72.0);
        let width = editor_chrome::gutter_width(ui, &"\n".repeat(110), &font);
        for label in ["88", "108", "111"] {
            let size = ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(label.into(), font.clone(), egui::Color32::WHITE)
                    .size()
            });
            assert!(width >= size.x + 16.0, "{label} must fit the gutter");
        }
    })
    .drop_without_applying_deltas();
}

#[test]
fn font_menu_selects_system_font() {
    let (Some(name), Some(last)) = (
        crate::fonts::families().first(),
        crate::fonts::families().last(),
    ) else {
        return;
    };
    for (width, zoom) in [(1100.0, 1.0), (600.0, 2.5)] {
        let mut app = editor();
        app.settings.mode = ViewMode::Edit;
        app.settings.zoom = zoom;
        let ctx = egui::Context::default();
        for _ in 0..4 {
            bar_frame(&mut app, &ctx, width, vec![]);
        }
        let menu = app.t("menu.font");
        bar_choose(&mut app, &ctx, width, menu);
        let texts = bar_choose(&mut app, &ctx, width, name);
        assert_eq!(app.settings.font.as_deref(), Some(name.as_str()));
        assert!(!texts
            .iter()
            .any(|text| text.galley.job.text == app.t("font.default")));
        bar_choose(&mut app, &ctx, width, menu);
        let texts = bar_frame(&mut app, &ctx, width, vec![]);
        let first = text(&texts, name);
        let point = first.pos + first.galley.size() / 2.0;
        bar_frame(
            &mut app,
            &ctx,
            width,
            vec![egui::Event::PointerMoved(point), wheel(0.0, -100_000.0)],
        );
        for frame in 0..30 {
            let texts = bar_frame(&mut app, &ctx, width, vec![]);
            if let Some(choice) = texts.iter().find(|text| text.galley.job.text == *last) {
                let point = choice.pos + choice.galley.size() / 2.0;
                assert!(point.y < 500.0 / zoom);
                bar_click(&mut app, &ctx, width, point);
                assert_eq!(app.settings.font.as_deref(), Some(last.as_str()));
                bar_choose(&mut app, &ctx, width, menu);
                let default = app.t("font.default");
                bar_choose(&mut app, &ctx, width, default);
                assert_eq!(app.settings.font, None);
                break;
            }
            assert_ne!(frame, 29, "last system font is not reachable by scrolling");
        }
    }
}

#[test]
fn font_menu_shows_custom_size_and_applies_preset() {
    for size in [15.0, 15.5, 8.0, 72.0] {
        let mut app = editor();
        app.settings.font_size = size;
        let ctx = egui::Context::default();
        let menu = app.t("menu.font");
        bar_choose(&mut app, &ctx, 1100.0, menu);
        let label = app.t("font.size");
        let texts = bar_choose(&mut app, &ctx, 1100.0, label);
        text(&texts, &size.to_string());
        bar_choose(&mut app, &ctx, 1100.0, "20");
        assert_eq!(app.settings.font_size, 20.0);
    }
}

#[test]
fn translated_menu_and_mode_labels_do_not_overlap() {
    for &lang in Lang::ALL {
        for (width, zoom) in [(1200.0, 1.0), (600.0, 1.0), (600.0, 2.5)] {
            let mut app = editor();
            app.settings.lang = Some(lang);
            app.settings.zoom = zoom;
            let ctx = egui::Context::default();
            crate::fonts::install_cjk_fallback(&ctx);
            for _ in 0..4 {
                bar_frame(&mut app, &ctx, width, vec![]);
            }
            let texts = bar_frame(&mut app, &ctx, width, vec![]);
            let mut labels = Vec::new();
            for key in [
                "menu.file",
                "menu.edit",
                "menu.view",
                "menu.language",
                "menu.theme",
                "menu.font",
                "menu.help",
                "mode.edit",
                "mode.preview",
                "mode.split",
                "mode.hybrid",
            ] {
                let label = app.t(key);
                let shape = if key.starts_with("mode.") {
                    texts
                        .iter()
                        .rfind(|text| text.galley.job.text == label)
                        .expect(label)
                } else {
                    text(&texts, label)
                };
                let rect = egui::Rect::from_min_size(shape.pos, shape.galley.size());
                assert!(
                    rect.min.x >= 0.0 && rect.max.x <= width / zoom,
                    "{lang:?} {width} {zoom}: {key} {rect:?}"
                );
                for (other, other_rect) in &labels {
                    assert!(
                        !rect.intersects(*other_rect),
                        "{lang:?} {width} {zoom}: {key} {rect:?} overlaps {other} {other_rect:?}"
                    );
                }
                labels.push((key, rect));
            }
            for (key, mode) in [
                ("mode.edit", ViewMode::Edit),
                ("mode.preview", ViewMode::Preview),
                ("mode.split", ViewMode::Split),
                ("mode.hybrid", ViewMode::Hybrid),
            ] {
                let rect = labels.iter().find(|(label, _)| *label == key).unwrap().1;
                bar_click(&mut app, &ctx, width, rect.center());
                assert_eq!(app.settings.mode, mode, "{lang:?} {width} {zoom}: {key}");
            }
            let font = app.t("menu.font");
            let texts = bar_choose(&mut app, &ctx, width, font);
            text(&texts, app.t("font.default"));
        }
    }
}

#[test]
fn open_uses_ui_encoding_and_normal_paths() {
    let dir = std::env::temp_dir().join(format!("mdweave-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (lang, source) in [
        (Lang::ZhTw, "中文"),
        (Lang::ZhCn, "中文"),
        (Lang::Ja, "日本語"),
        (Lang::Ko, "한국어"),
        (Lang::En, "café"),
    ] {
        let encoding = Encoding::fallback(lang);
        let path = dir.join(format!("{lang:?}.md"));
        std::fs::write(&path, encoding.encode(source).unwrap()).unwrap();
        let mut app = editor();
        app.settings.lang = Some(lang);
        app.open_path(&path.canonicalize().unwrap());
        let document = &app.tabs[app.active_tab].document;
        assert_eq!(document.text(), source);
        assert_eq!(document.encoding(), encoding);
        assert_eq!(document.path(), Some(path.as_path()));
        let count = app.tabs.len();
        app.open_path(&path);
        assert_eq!(app.tabs.len(), count);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn crlf_enter_saves_as_crlf() {
    let path = std::env::temp_dir().join(format!("mdweave-crlf-enter-{}.md", std::process::id()));
    std::fs::write(&path, b"first\r\nsecond\r\n").unwrap();
    let mut app = editor();
    app.settings.mode = ViewMode::Edit;
    app.open_path(&path);
    let ctx = egui::Context::default();
    pane_frame(&mut app, &ctx, 600.0, vec![]);
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![key(egui::Key::End, egui::Modifiers::CTRL)],
    );
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    pane_frame(
        &mut app,
        &ctx,
        600.0,
        vec![egui::Event::Text("third".into())],
    );
    assert!(app.save());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"first\r\nsecond\r\n\r\nthird"
    );
    assert!(!app.tabs[app.active_tab].document.is_modified());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_reopen_preserves_unsaved_text() {
    let path = std::env::temp_dir().join(format!("mdweave-reopen-{}.md", std::process::id()));
    std::fs::write(&path, [0xff]).unwrap();
    let mut app = editor();
    app.settings.lang = Some(Lang::En);
    app.settings.mode = ViewMode::Edit;
    app.open_path(&path);
    app.tabs[app.active_tab]
        .document
        .text_mut()
        .push_str(" edited");
    let source = app.tabs[app.active_tab].document.text().to_owned();
    let ctx = egui::Context::default();
    app.request(&ctx, PendingAction::Reopen(Encoding::Utf8));
    assert_eq!(app.modal, Modal::UnsavedChanges);
    pane_frame(&mut app, &ctx, 600.0, vec![]);
    let texts = pane_frame(&mut app, &ctx, 600.0, vec![]);
    let discard = text(&texts, app.t("dialog.discard"));
    let point = discard.pos + discard.galley.size() / 2.0;
    click(&mut app, &ctx, 600.0, point, egui::PointerButton::Primary);
    assert!(matches!(app.modal, Modal::Error(_)));
    let document = &app.tabs[app.active_tab].document;
    assert_eq!(document.text(), source);
    assert!(document.is_modified());
    assert_eq!(std::fs::read(&path).unwrap(), [0xff]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn session_exit_and_restore() {
    let dir = std::env::temp_dir().join(format!("mde-hotexit-app-{}", std::process::id()));
    let mut app = editor();
    app.backups = Backups::new(Some(dir.clone()));
    app.tabs[0].document.text_mut().push_str("scratch");
    app.new_document();
    app.tabs[1].document.text_mut().push_str("file text");
    let path = dir.join("file.md");
    std::fs::create_dir_all(&dir).expect("directory");
    assert!(app.save_to(&path));
    app.tabs[1].document.text_mut().push_str(" unsaved");
    eframe::App::on_exit(&mut app);

    let mut relaunched = editor();
    relaunched.backups = Backups::new(Some(dir.clone()));
    assert!(relaunched.restore_session());
    assert_eq!(relaunched.tabs.len(), 2);
    assert_eq!(relaunched.active_tab, 1);
    assert_eq!(relaunched.tabs[0].document.text(), "scratch");
    assert_eq!(relaunched.tabs[1].document.text(), "file text unsaved");
    assert!(relaunched.window_title().starts_with('*'));
    assert!(relaunched.save_to(&path));
    assert!(!relaunched.tabs[1].document.is_modified());
    relaunched.tabs[0].document.mark_saved();
    relaunched.close_tab(0);
    let mut again = editor();
    again.backups = Backups::new(Some(dir.clone()));
    assert!(again.restore_session());
    assert_eq!(again.tabs.len(), 1);
    assert!(!again.tabs[0].document.is_modified());
    assert_eq!(again.tabs[0].document.text(), "file text unsaved");
    std::fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn save_as_cannot_overwrite_a_file_owned_by_another_tab() {
    let dir = std::env::temp_dir().join(format!("mde-saveas-tabs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("directory");
    let path = dir.join("owned.md");
    std::fs::write(&path, "disk").expect("fixture");
    let mut app = editor();
    app.open_path(&path);
    app.tabs[1].document.text_mut().push_str(" dirty owner");
    app.new_document();
    app.tabs[2].document.text_mut().push_str("other document");
    assert!(!app.save_to(&path));
    assert_eq!(
        std::fs::read_to_string(&path).expect("disk unchanged"),
        "disk"
    );
    assert_eq!(app.tabs[1].document.text(), "disk dirty owner");
    assert!(app.tabs[2].document.path().is_none());
    std::fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn keyboard_new_and_cycle_focus_the_visible_source_editor() {
    let mut app = editor();
    let ctx = egui::Context::default();
    app.settings.mode = ViewMode::Edit;
    hybrid_frame(&mut app, &ctx, vec![]);
    hybrid_frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::N, egui::Modifiers::COMMAND)],
    );
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text("second".to_owned())]);
    assert_eq!(app.tabs[1].document.text(), "second");
    hybrid_frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Tab, egui::Modifiers::CTRL)],
    );
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text("first".to_owned())]);
    assert_eq!(app.tabs[0].document.text(), "first");
    assert_eq!(app.tabs[1].document.text(), "second");
}

#[test]
fn mode_switch_keeps_cursor() {
    let mut app = editor();
    let ctx = egui::Context::default();
    app.settings.mode = ViewMode::Edit;
    hybrid_frame(&mut app, &ctx, vec![]);
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text("first".to_owned())]);
    app.settings.mode = ViewMode::Hybrid;
    hybrid_frame(&mut app, &ctx, vec![]);
    hybrid_frame(
        &mut app,
        &ctx,
        vec![egui::Event::Text(" second".to_owned())],
    );
    app.settings.mode = ViewMode::Edit;
    hybrid_frame(&mut app, &ctx, vec![]);
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text(" third".to_owned())]);
    assert_eq!(app.tabs[0].document.text(), "first second third");
}

#[test]
fn hybrid_enter_and_undo() {
    let mut app = editor();
    let ctx = egui::Context::default();
    app.tabs[0] = Tab::new(Document::from_text("中文"));
    app.settings.mode = ViewMode::Edit;
    hybrid_frame(&mut app, &ctx, vec![]);
    let id = app.tabs[0].editor_id;
    let mut state = egui::text_edit::TextEditState::load(&ctx, id).expect("source state");
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(2),
        )));
    state.store(&ctx, id);
    app.settings.mode = ViewMode::Hybrid;
    hybrid_frame(&mut app, &ctx, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(id)));
    hybrid_frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.tabs[0].document.text(), "中文\n");
    hybrid_frame(&mut app, &ctx, vec![egui::Event::Text("next".to_owned())]);
    assert_eq!(app.tabs[0].document.text(), "中文\nnext");
    hybrid_frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
    );
    assert_eq!(app.tabs[0].document.text(), "中文");
}

#[test]
fn hybrid_formatting_shortcuts_use_whole_document_selection() {
    let mut app = editor();
    let ctx = egui::Context::default();
    app.tabs[0] = Tab::new(Document::from_text("first\nsecond"));
    app.settings.mode = ViewMode::Hybrid;
    hybrid_frame(&mut app, &ctx, vec![]);
    let id = app.tabs[0].editor_id;
    let mut state = egui::text_edit::TextEditState::load(&ctx, id).expect("editor state");
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(6),
            egui::text::CCursor::new(12),
        )));
    state.store(&ctx, id);
    hybrid_frame(
        &mut app,
        &ctx,
        vec![key(egui::Key::B, egui::Modifiers::COMMAND)],
    );
    hybrid_frame(&mut app, &ctx, vec![]);
    assert_eq!(app.tabs[0].document.text(), "first\n**second**");
    assert_eq!(app.tabs[0].document.stats().lines, 2);
}

fn app_frame(app: &mut MdWeave, ctx: &egui::Context) -> egui::FullOutput {
    let mut frame = eframe::Frame::_new_kittest();
    ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        },
        |ui| eframe::App::ui(app, ui, &mut frame),
    )
}

fn sent_titles(output: &egui::FullOutput) -> Vec<String> {
    output
        .viewport_output
        .values()
        .flat_map(|viewport| &viewport.commands)
        .filter_map(|command| match command {
            egui::ViewportCommand::Title(title) => Some(title.clone()),
            _ => None,
        })
        .collect()
}

fn idle_frames(
    app: &mut MdWeave,
    ctx: &egui::Context,
    frames: usize,
) -> (Vec<String>, Vec<std::time::Duration>) {
    let mut titles = Vec::new();
    let mut delays = Vec::new();
    for _ in 0..frames {
        let output = app_frame(app, ctx);
        titles.extend(sent_titles(&output));
        delays.push(output.viewport_output[&egui::ViewportId::ROOT].repaint_delay);
        output.drop_without_applying_deltas();
    }
    (titles, delays)
}

#[test]
fn native_title_bar_keeps_the_system_theme() {
    let mut app = editor();
    let ctx = egui::Context::default();
    for theme in [Theme::Light, Theme::Dark] {
        app.settings.theme = theme;
        for _ in 0..3 {
            let output = app_frame(&mut app, &ctx);
            let themed = output
                .viewport_output
                .values()
                .flat_map(|viewport| &viewport.commands)
                .any(|command| matches!(command, egui::ViewportCommand::SetTheme(_)));
            output.drop_without_applying_deltas();
            assert!(!themed, "{theme:?}");
        }
    }
}

#[test]
fn idle_window_sets_its_title_once_and_stops_repainting() {
    for mode in [
        ViewMode::Edit,
        ViewMode::Preview,
        ViewMode::Split,
        ViewMode::Hybrid,
    ] {
        let mut app = editor();
        app.settings.mode = mode;
        app.tabs[0] = Tab::new(Document::from_text("# Title\n\nText\n"));
        let ctx = egui::Context::default();
        let (titles, delays) = idle_frames(&mut app, &ctx, 10);
        assert_eq!(titles, vec![app.window_title()], "{mode:?}");
        assert!(
            delays[5..].iter().all(|delay| !delay.is_zero()),
            "{mode:?} keeps repainting: {delays:?}"
        );

        app.tabs[0].document.text_mut().push('x');
        let (titles, _) = idle_frames(&mut app, &ctx, 5);
        assert_eq!(titles, vec![app.window_title()], "{mode:?}");
        let dirty = app.window_title();
        assert!(dirty.starts_with('*'), "{dirty}");

        app.add_document(Document::from_text("second"));
        let (titles, _) = idle_frames(&mut app, &ctx, 5);
        assert_eq!(titles, vec![app.window_title()], "{mode:?}");
        assert_ne!(app.window_title(), dirty);

        app.close_tab(1);
        let (titles, _) = idle_frames(&mut app, &ctx, 5);
        assert_eq!(titles, vec![dirty], "{mode:?}");
    }
}
