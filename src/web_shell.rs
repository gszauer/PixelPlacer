//! Browser event bridge from PhotoCraft's web host. Documents and gestures belong to the editor.
use eframe::egui;
use photocraft_ui_egui::{PhotocraftApp, PlaceInbox};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};
use wasm_bindgen::JsCast as _;

type Inbox = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

pub struct WebShell {
    app: Box<PhotocraftApp>,
    inbox: Inbox,
    place_inbox: PlaceInbox,
    unsaved: Arc<AtomicBool>,
}

impl WebShell {
    pub fn new(mut app: Box<PhotocraftApp>, canvas: &web_sys::HtmlCanvasElement) -> Self {
        let inbox = Inbox::default();
        let place_inbox = PlaceInbox::default();
        app.services.inbox = Some(inbox.clone());
        app.services.place_inbox = Some(place_inbox.clone());
        app.services.cursor_pos = Some(drag_pos_service(canvas.clone(), listen_drag(canvas)));
        let unsaved = Arc::new(AtomicBool::new(app.has_unsaved_work()));
        guard_unload(unsaved.clone());
        Self {
            app,
            inbox,
            place_inbox,
            unsaved,
        }
    }
}
/// The pointer in a drag over the page, in CSS pixels relative to the viewport (`clientX`,
/// `clientY`): the last `dragover` or `drop` event's.
type DragPos = Rc<Cell<Option<(f32, f32)>>>;

/// Follows files dragged over the canvas. eframe's drop events carry no pointer position and the
/// page gets no pointer events during a drag, so this is where a drop lands: on the document's
/// canvas it places the files, elsewhere it opens them (#5749).
fn listen_drag(target: &web_sys::HtmlCanvasElement) -> DragPos {
    use wasm_bindgen::closure::Closure;
    let pos = DragPos::default();
    for kind in ["dragover", "drop"] {
        let pos = pos.clone();
        // A DragEvent is a MouseEvent: only its client position is read.
        let cb = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |e: web_sys::MouseEvent| {
            pos.set(Some((e.client_x() as f32, e.client_y() as f32)))
        });
        if target
            .add_event_listener_with_callback(kind, cb.as_ref().unchecked_ref())
            .is_ok()
        {
            cb.forget();
        }
    }
    pos
}

/// `Services::cursor_pos` for the web: the last drag position in egui points, mapped as eframe
/// maps pointer events (relative to the canvas, divided by the zoom factor).
fn drag_pos_service(
    canvas: web_sys::HtmlCanvasElement,
    pos: DragPos,
) -> photocraft_ui_egui::CursorPosFn {
    Box::new(move |ctx: &egui::Context| {
        let (x, y) = pos.get()?;
        let rect = canvas.get_bounding_client_rect();
        let zoom = ctx.zoom_factor();
        (zoom.is_finite() && zoom > 0.0).then(|| {
            egui::pos2(
                (x - rect.left() as f32) / zoom,
                (y - rect.top() as f32) / zoom,
            )
        })
    })
}

fn guard_unload(unsaved: Arc<AtomicBool>) {
    use wasm_bindgen::closure::Closure;
    let Some(window) = web_sys::window() else {
        return;
    };
    let cb = Closure::<dyn FnMut(web_sys::BeforeUnloadEvent)>::new(
        move |e: web_sys::BeforeUnloadEvent| {
            if unsaved.load(Ordering::Relaxed) {
                e.prevent_default();
                // Older browsers show the prompt only when a return value is set.
                e.set_return_value("");
            }
        },
    );
    if window
        .add_event_listener_with_callback("beforeunload", cb.as_ref().unchecked_ref())
        .is_ok()
    {
        cb.forget();
    }
}

impl eframe::App for WebShell {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // A tap reaches eframe as Pointer Events and Touch Events: keep one press per tap, or the
        // twin press closes the menu the first one opened (#2095).
        photocraft_ui_egui::touch_twins::drop_twins(ctx, raw_input);
        // The clipboard key mapping (`Event::PasteImage`), legacy pinch, pen-hold and titlebar
        // normalization live in the app hook and must run here too.
        // Consume the browser handles before the desktop tab-strip drop target also sees them.
        let dropped = std::mem::take(&mut raw_input.dropped_files);
        if !dropped.is_empty() {
            let names: Vec<String> = dropped
                .iter()
                .map(|f| {
                    f.path()
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "dropped".into())
                })
                .collect();
            // Decided now, where the drop landed: on the document's canvas the files are placed
            // as layers (as on the desktop), elsewhere opened.
            let places = self.app.dropped_on_canvas(ctx, &names);
            let target_doc = self.app.session.active().map(|st| st.doc.id);
            let files: Vec<_> = dropped
                .into_iter()
                .zip(names)
                .zip(places)
                .map(|((f, name), place)| (f, name, place, target_doc))
                .collect();
            let (inbox, place_inbox) = (self.inbox.clone(), self.place_inbox.clone());
            let ctx = ctx.clone();
            // One after another, so they open or place in the order they were dropped.
            wasm_bindgen_futures::spawn_local(async move {
                for (f, name, place, target_doc) in files {
                    match f.bytes_async().await {
                        Ok(bytes) => {
                            if place {
                                if let Some(doc) = target_doc {
                                    let mut queued =
                                        place_inbox.lock().unwrap_or_else(PoisonError::into_inner);
                                    let held = queued
                                        .iter()
                                        .fold(0usize, |sum, (_, _, b)| sum.saturating_add(b.len()));
                                    // Reads that finish before the next frame drains the inbox are
                                    // bounded like the app's own drop queue.
                                    if photocraft_ui_egui::file_open::place_inbox_takes(
                                        queued.len(),
                                        held,
                                        bytes.len(),
                                    ) {
                                        queued.push((doc, name, bytes));
                                    } else {
                                        web_sys::console::warn_1(
                                            &format!("Could not place {name}: drop queue is full")
                                                .into(),
                                        );
                                    }
                                }
                            } else {
                                inbox
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .push((name, bytes));
                            }
                            ctx.request_repaint();
                        }
                        Err(e) => {
                            web_sys::console::error_1(&format!("Could not read {name}: {e}").into())
                        }
                    }
                }
            });
        }

        eframe::App::raw_input_hook(&mut self.app, ctx, raw_input);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
        self.unsaved
            .store(self.app.has_unsaved_work(), Ordering::Relaxed);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        self.unsaved
            .store(self.app.has_unsaved_work(), Ordering::Relaxed);
    }

    fn on_exit(&mut self) {
        self.app.on_exit();
    }
}
