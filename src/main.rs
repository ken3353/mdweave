#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use mdweave::app::MdWeave;

const APP_ID: &str = "mdweave";

fn load_icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .expect("embedded icon is a valid PNG")
        .into_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().unwrap_or_default();
        velopack::VelopackApp::build()
            .on_after_install_fast_callback(|_| {
                let _ = mdweave::registry::register(&exe);
            })
            .on_after_update_fast_callback(|_| {
                let _ = mdweave::registry::register(&exe);
            })
            .on_before_uninstall_fast_callback(|_| {
                let _ = mdweave::registry::unregister();
            })
            .run();
    }
    #[cfg(not(windows))]
    velopack::VelopackApp::build().run();
    let file_arg = std::env::args_os()
        .skip(1)
        .find(|arg| !arg.to_string_lossy().starts_with("--"))
        .map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([600.0, 400.0])
            .with_title("mdweave")
            .with_icon(Arc::new(load_icon()))
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| Ok(Box::new(MdWeave::new(cc, file_arg)))),
    )
}
