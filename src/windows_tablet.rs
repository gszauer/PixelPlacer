//! Windows tablet services from the PhotoCraft desktop host.
use photocraft_tablet::Sample;
use photocraft_ui_egui::stylus::{PenSample, StylusFeed};

/// A tablet sample as the UI's pen sample.
pub fn pen_sample(s: Sample) -> PenSample {
    PenSample {
        pressure: s.pressure,
        tilt_x: s.tilt_x,
        tilt_y: s.tilt_y,
        rotation: s.rotation,
        eraser: s.eraser,
    }
    .sanitized()
}

/// Writes tablet samples into `feed` (`None` = a mouse).
pub fn sink(feed: StylusFeed) -> impl Fn(Option<Sample>) + Send + 'static {
    move |s| feed.set(s.map(pen_sample))
}

/// Install the Windows pointer message hooks (main thread; keep the result until the event loop
/// returns). On failure this logs why: the pen barrel button and eraser end are then missed.
pub fn install_windows() -> Option<photocraft_tablet::windows::Monitor> {
    let monitor = photocraft_tablet::windows::Monitor::install()
        .map_err(|e| eprintln!("{e}"))
        .ok()?;
    if !monitor.tracks_leave() {
        eprintln!(
            "tablet input: the WH_CALLWNDPROC hook did not install, so the pen leaving the window may be missed"
        );
    }
    Some(monitor)
}

/// Installs the WinTab backend on the real PhotoCraft window and returns its per-frame poll.
///
/// `enabled` is Preferences > Tools > Pen Tablet > Tablet input set to WinTab. With Windows Ink disabled there, the vendor
/// driver still moves the cursor; this backend only supplies pressure/tilt/rotation/eraser
/// through the normal stylus feed. On failure it logs why and leaves Windows Ink untouched.
pub fn install_wintab(
    cc: &eframe::CreationContext<'_>,
    feed: &StylusFeed,
    enabled: bool,
) -> Option<photocraft_ui_egui::TabletPollFn> {
    if !enabled {
        return None;
    }
    use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
    let hwnd = match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => handle.hwnd.get(),
        _ => return None,
    };
    let ctx = cc.egui_ctx.clone();
    if let Err(error) =
        photocraft_tablet::wintab::install(hwnd, Box::new(move || ctx.request_repaint()))
    {
        eprintln!("WinTab backend: {error}");
        return None;
    }
    let sink = sink(feed.clone());

    Some(Box::new(move |focused| {
        photocraft_tablet::wintab::poll(focused, &|sample| {
            sink(sample);
        });
    }))
}
