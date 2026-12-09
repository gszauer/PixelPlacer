#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod adjust;
#[cfg(target_os = "macos")]
mod apple_events;
#[cfg(test)]
mod editor_tests;
mod engine_app;
mod engine_project;
mod model;
mod project;
mod render;
#[cfg(target_arch = "wasm32")]
mod web_files;
#[cfg(target_arch = "wasm32")]
mod web_recovery;
#[cfg(target_arch = "wasm32")]
mod web_shell;
#[cfg(target_os = "windows")]
mod windows_tablet;

#[cfg(target_os = "macos")]
fn configure_macos_menus() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSWindow;
    use objc2_foundation::{NSUserDefaults, ns_string};

    // Document tabs live in the editor. Opt out before AppKit adds native tab commands to View.
    let main_thread = MainThreadMarker::new().expect("macOS startup runs on the main thread");
    NSWindow::setAllowsAutomaticWindowTabbing(false, main_thread);

    let defaults = NSUserDefaults::standardUserDefaults();
    // AppKit supplies the full-screen item separately from the editor's View menu.
    defaults.setBool_forKey(false, ns_string!("NSFullScreenMenuItemEverywhere"));
    // AppKit checks these app preferences when it installs its text services in the Edit menu.
    defaults.setBool_forKey(true, ns_string!("NSDisabledDictationMenuItem"));
    defaults.setBool_forKey(true, ns_string!("NSDisabledCharacterPaletteMenuItem"));
    // The system insertion menu supplies both AutoFill and Writing Tools.
    defaults.setBool_forKey(false, ns_string!("NSAutoFillSystemInsertMenuEnabled"));
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    configure_macos_menus();
    photocraft_ui_egui::type_tool::warm_fonts();
    let paths: Vec<_> = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect();
    let icon = image::load_from_memory(include_bytes!("../assets/pixelplacer.png"))
        .expect("embedded application icon")
        .into_rgba8();
    let mut options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_icon(eframe::egui::IconData {
                width: icon.width(),
                height: icon.height(),
                rgba: icon.into_raw(),
            })
            .with_inner_size([1280., 820.])
            .with_min_inner_size([600., 420.]),
        ..Default::default()
    };
    // The Wayland app id matches the `.desktop` file and icon name (packaging/linux). eframe would
    // name its storage folder after it, so the window state stays where it was.
    #[cfg(target_os = "linux")]
    {
        options.viewport = options
            .viewport
            .with_app_id(photocraft_ui_egui::os_window::app_id());
        options.persistence_path =
            eframe::storage_dir("PixelPlacer").map(|dir| dir.join("app.ron"));
    }
    photocraft_ui_egui::gpu_canvas::use_adapter_limits(&mut options.wgpu_options.wgpu_setup);
    #[cfg(target_os = "macos")]
    let apple_events = apple_events::AppleEvents::install();
    #[cfg(target_os = "macos")]
    let apple_events = &apple_events;
    eframe::run_native(
        "PixelPlacer",
        options,
        Box::new(move |cc| {
            let mut app = engine_app::create(cc, paths.is_empty());
            #[cfg(target_os = "macos")]
            {
                app.services.os_events = Some(apple_events.connect(&cc.egui_ctx));
            }
            for path in paths {
                if let Err(err) = app.open_path(&path.to_string_lossy()) {
                    app.ui.status_error = true;
                    app.ui.status = err;
                }
            }
            Ok(app)
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;
    wasm_bindgen_futures::spawn_local(async {
        let doc = web_sys::window().unwrap().document().unwrap();
        let canvas: web_sys::HtmlCanvasElement =
            doc.get_element_by_id("editor").unwrap().dyn_into().unwrap();

        let recovered = web_recovery::read().await;
        let pen_target = canvas.clone();
        let mut options = eframe::WebOptions::default();
        photocraft_ui_egui::gpu_canvas::use_adapter_limits(&mut options.wgpu_options.wgpu_setup);
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(move |cc| {
                    let app = engine_app::create(cc, recovered.is_empty(), recovered);
                    engine_app::listen_pen(&pen_target, app.stylus.feed.clone());
                    Ok(Box::new(web_shell::WebShell::new(app, &pen_target)))
                }),
            )
            .await;
        if let Some(message) = doc.get_element_by_id("loading") {
            match result {
                Ok(()) => message.remove(),
                Err(e) => {
                    message.set_text_content(Some(&format!("PixelPlacer could not start: {e:?}")))
                }
            }
        }
    });
}
