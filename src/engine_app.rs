//! PixelPlacer’s desktop and browser services. The session owns the open documents.
use eframe::egui;
use photocraft_engine::Session;
use photocraft_ui_egui::{PhotocraftApp, Services};

pub fn create(
    cc: &eframe::CreationContext<'_>,
    blank: bool,
    #[cfg(target_arch = "wasm32")] recovered: Vec<photocraft_ui_egui::Recoverable>,
) -> Box<PhotocraftApp> {
    let ctx = &cc.egui_ctx;
    PhotocraftApp::setup_context(ctx, Default::default());
    let services = Services {
        app_version: env!("CARGO_PKG_VERSION"),
        import: Some(Box::new(crate::engine_project::load)),
        export: Some(Box::new(crate::engine_project::save)),
        ..platform(
            ctx,
            #[cfg(target_arch = "wasm32")]
            recovered,
        )
    };
    let mut app = PhotocraftApp::with_context(ctx.clone(), Session::new(), services);
    if let Some(rs) = cc.wgpu_render_state.clone() {
        app.set_wgpu(rs);
    }
    app.ui.panels.context_task_bar = false;
    app.ui
        .layers_settings
        .options
        .use_default_masks_on_fill_layers = false;
    #[cfg(target_os = "windows")]
    {
        let monitor = crate::windows_tablet::install_windows();
        app.services.at_exit = Some(Box::new(move || drop(monitor)));
        app.services.pen_end = Some(Box::new(photocraft_tablet::windows::take_pen_end));
        app.services.right_button_down =
            Some(Box::new(photocraft_tablet::windows::is_barrel_button_down));
        app.services.tablet_poll = crate::windows_tablet::install_wintab(
            cc,
            &app.stylus.feed,
            app.session.prefs().tools.tablet_input == photocraft_engine::prefs::TabletInput::WinTab,
        );
    }
    if blank {
        let _ = app.session.execute("file.new", serde_json::json!({"name":"Untitled-1","width":800,"height":600,"background":"transparent"}));
    }
    #[cfg(target_os = "macos")]
    {
        app.services.native_menu = photocraft_ui_egui::native_menu::install(ctx, &mut app);
        app.ui.panels.menu_bar = app.services.native_menu.is_none();
    }
    app
}

#[cfg(not(target_arch = "wasm32"))]
fn platform(ctx: &egui::Context) -> Services {
    use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc};
    let repaint = ctx.clone();
    let (files, panels) =
        craft_dialogs::service::FileService::new(craft_host::Wake::new(move || {
            repaint.request_repaint()
        }));
    let config = directories::ProjectDirs::from("org", "PixelPlacer", "PixelPlacer")
        .map(|d| d.config_dir().to_owned());
    let settings = craft_settings::SettingsStore::open_with(
        photocraft_engine::prefs::store_options(config.as_deref()),
    );
    let recovery = recovery_services(config.map(|p| p.join("engine-recovery")));
    let clipboard = Rc::new(RefCell::new(None::<arboard::Clipboard>));
    let read_clip = clipboard.clone();
    let mut services = Services {
        files: Some(Arc::new(files)),
        file_panels: Some(panels),
        write: Some(Box::new(|path, bytes| {
            crate::project::write_atomic(Path::new(path), bytes)
        })),
        file_stamp: Some(Box::new(|p| {
            let meta = std::fs::metadata(p).ok()?;
            Some(photocraft_ui_egui::FileStamp {
                len: meta.len(),
                modified: meta.modified().ok(),
            })
        })),
        clipboard_set_image: Some(Box::new(move |w, h, bytes| {
            let mut slot = clipboard.borrow_mut();
            if slot.is_none() {
                *slot = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
            }
            slot.as_mut()
                .unwrap()
                .set_image(arboard::ImageData {
                    width: w as usize,
                    height: h as usize,
                    bytes: bytes.into(),
                })
                .map_err(|e| e.to_string())
        })),
        clipboard_get_image: Some(Box::new(move || {
            let mut slot = read_clip.borrow_mut();
            if slot.is_none() {
                *slot = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
            }
            match slot.as_mut().unwrap().get_image() {
                Ok(im) => Ok(Some((
                    im.width as u32,
                    im.height as u32,
                    im.bytes.into_owned(),
                ))),
                Err(arboard::Error::ContentNotAvailable) => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        })),
        settings: Some(settings),
        ..recovery
    };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let feed = photocraft_ui_egui::stylus::StylusFeed::of(ctx);
        let sink = move |s: Option<photocraft_tablet::Sample>| {
            feed.set(s.map(|s| {
                photocraft_ui_egui::stylus::PenSample {
                    pressure: s.pressure,
                    tilt_x: s.tilt_x,
                    tilt_y: s.tilt_y,
                    rotation: s.rotation,
                    eraser: s.eraser,
                }
                .sanitized()
            }))
        };
        #[cfg(target_os = "macos")]
        {
            let monitor = photocraft_tablet::macos::Monitor::install(sink).ok();
            services.at_exit = Some(Box::new(move || drop(monitor)));
        }
        #[cfg(target_os = "linux")]
        if std::env::var_os("DISPLAY").is_some() {
            let _ = photocraft_tablet::x11::spawn(None, sink);
        }
    }
    services
}

#[cfg(not(target_arch = "wasm32"))]
mod recovery {
    use super::Services;
    use photocraft_doc::Document;
    use photocraft_format::RecoveryStore;
    use photocraft_ui_egui::Recoverable;
    use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};
    type SharedRecovery = Rc<RefCell<Option<RecoveryStore>>>;

    /// Run `f` on the recovery store (`Err` without a config directory). The service closures never
    /// call each other, so the store is never borrowed twice.
    fn with_store<R>(
        store: &SharedRecovery,
        f: impl FnOnce(&mut RecoveryStore) -> R,
    ) -> Result<R, String> {
        let mut slot = store
            .try_borrow_mut()
            .map_err(|_| "crash recovery is busy".to_string())?;
        Ok(f(slot.as_mut().ok_or("no config directory")?))
    }

    /// Crash recovery: background incremental .pcraft autosaves into `dir` (`None`: no config
    /// directory, so autosaves fail and nothing is recovered). Recovered documents keep their entries
    /// until a newer autosave replaces them or they're saved or closed (see [`RecoveryStore`]).
    pub(super) fn recovery_services(dir: Option<PathBuf>) -> Services {
        let recover_dir = dir.clone();
        let store: SharedRecovery = Rc::new(RefCell::new(dir.map(RecoveryStore::new)));
        let (s1, s2, s4, s5) = (store.clone(), store.clone(), store.clone(), store.clone());
        Services {
            autosave: Some(Box::new(
                move |doc: &Arc<Document>, revision: u64, path: Option<&str>| {
                    with_store(&s1, |s| {
                        s.autosave_checked(doc, revision, path.map(str::to_string))
                    })?
                },
            )),
            autosave_results: Some(Box::new(move || {
                with_store(&s4, |s| s.take_completed()).unwrap_or_default()
            })),
            flush_autosaves: Some(Box::new(move || {
                with_store(&s5, RecoveryStore::flush).unwrap_or_default()
            })),
            discard_autosave: Some(Box::new(move |id: u64| {
                let _ = with_store(&s2, |s| s.discard(id));
            })),
            recover: Some(Box::new(move || {
                let Some(dir) = recover_dir.as_ref() else {
                    return Vec::new();
                };
                photocraft_format::list_recovery(dir)
                    .into_iter()
                    .map(|e| Recoverable {
                        key: e.info.key.clone(),
                        name: e.info.document_name.clone(),
                        path: e.info.original_path.clone(),
                        load: Box::new(move || {
                            photocraft_format::recover(&e).map_err(|e| e.to_string())
                        }),
                    })
                    .collect()
            })),
            adopt_autosave: Some(Box::new(move |id: u64, key: &str| {
                let _ = with_store(&store, |s| s.adopt(id, key));
            })),
            ..Default::default()
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
use recovery::recovery_services;
#[cfg(target_arch = "wasm32")]
fn platform(ctx: &egui::Context, recovered: Vec<photocraft_ui_egui::Recoverable>) -> Services {
    use photocraft_ui_egui::{FileDialogAnswer, FileDialogRequest};
    const OPEN_EXTS: &[&str] = &[
        "pp", "pcraft", "psd", "psb", "png", "jpg", "jpeg", "bmp", "gif", "tga", "hdr", "abr",
        "grd",
    ];
    Services {
        file_dialog: Some(Box::new(|request, _parent, reply| match request {
            // The browser's file picker hands over the files' contents, not paths. File › Open
            // asks for several files (`multiple`), each opened in its own tab.
            FileDialogRequest::Open {
                multiple,
                extensions,
                ..
            } => wasm_bindgen_futures::spawn_local(async move {
                let dialog = if let Some(exts) = extensions {
                    rfd::AsyncFileDialog::new().add_filter("Supported Files", &exts)
                } else {
                    rfd::AsyncFileDialog::new().add_filter("All Formats", OPEN_EXTS)
                };
                let answer = if multiple {
                    match dialog.pick_files().await {
                        Some(picked) if !picked.is_empty() => {
                            let mut files = Vec::with_capacity(picked.len());
                            for file in picked {
                                files.push((file.file_name(), file.read().await));
                            }
                            Some(FileDialogAnswer::ContentsMany(files))
                        }
                        _ => None,
                    }
                } else {
                    match dialog.pick_file().await {
                        Some(file) => Some(FileDialogAnswer::Contents(
                            file.file_name(),
                            file.read().await,
                        )),
                        None => None,
                    }
                };
                reply.send(answer);
            }),
            // Browser folder handles cannot be represented as filesystem paths for engine commands.
            FileDialogRequest::Folder { .. } => reply.send(None),
            // No save dialog on the web: the suggested name becomes the download name.
            FileDialogRequest::Save { suggested } => {
                let name = std::path::Path::new(&suggested)
                    .file_name()
                    .map_or_else(|| suggested.clone(), |n| n.to_string_lossy().to_string());
                reply.send(Some(FileDialogAnswer::SaveTo(name)));
            }
        })),
        write: Some(Box::new(|path: &str, bytes: &[u8]| download(path, bytes))),
        // A download may be cancelled and never reports back: it doesn't save the document.
        write_unconfirmed: true,
        load_prefs: Some(Box::new(|| {
            web_sys::window()?
                .local_storage()
                .ok()??
                .get_item("pixelplacer.engine.settings")
                .ok()?
        })),
        save_prefs: Some(Box::new(|data| {
            web_sys::window()
                .and_then(|w| w.local_storage().ok().flatten())
                .ok_or("No local storage")?
                .set_item("pixelplacer.engine.settings", data)
                .map_err(|e| format!("{e:?}"))
        })),
        ..crate::web_recovery::services(ctx, recovered)
    }
}
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast as _;
#[cfg(target_arch = "wasm32")]
fn download(path: &str, bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "PixelPlacer.pp".into());
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime_for(&name));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(js)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js)?;
    let a: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(js)?
        .dyn_into()
        .map_err(|_| "not an anchor")?;
    a.set_href(&url);
    a.set_download(&name);
    a.style().set_property("display", "none").map_err(js)?;
    let body = document.body().ok_or("no body")?;
    body.append_child(&a).map_err(js)?;
    a.click();
    a.remove();
    // Revoke after the click has been dispatched; the download keeps its own reference.
    let revoke = wasm_bindgen::closure::Closure::once_into_js(move || {
        web_sys::Url::revoke_object_url(&url).ok();
    });
    window
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 10_000)
        .map_err(js)?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn mime_for(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("tif" | "tiff") => "image/tiff",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("psd" | "psb") => "image/vnd.adobe.photoshop",
        Some("ora") => "image/openraster",
        Some("kra" | "krz") => "application/x-krita",
        _ => "application/octet-stream",
    }
}

#[cfg(target_arch = "wasm32")]
pub fn listen_pen(
    target: &web_sys::HtmlCanvasElement,
    feed: photocraft_ui_egui::stylus::StylusFeed,
) {
    use photocraft_ui_egui::stylus::PenSample;
    use wasm_bindgen::closure::Closure;
    for kind in [
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
        "pointerleave",
    ] {
        let feed = feed.clone();
        let cb =
            Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |e: web_sys::PointerEvent| {
                let ty = e.type_();
                if ty == "pointerup" && e.pointer_type() == "pen" {
                    return;
                }
                let pen = e.pointer_type() == "pen"
                    && e.buttons() != 0
                    && ty != "pointercancel"
                    && ty != "pointerleave";
                // W3C Pointer Events: `buttons` bit 5 (32) is the pen's eraser.
                let eraser = e.buttons() & 32 != 0;
                feed.set(pen.then(|| PenSample {
                    pressure: e.pressure(),
                    tilt_x: e.tilt_x() as f32,
                    tilt_y: e.tilt_y() as f32,
                    rotation: e.twist() as f32,
                    eraser,
                }));
            });
        if target
            .add_event_listener_with_callback(kind, cb.as_ref().unchecked_ref())
            .is_ok()
        {
            cb.forget();
        }
    }
}
