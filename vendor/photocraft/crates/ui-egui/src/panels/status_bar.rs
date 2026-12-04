use craft::behavior::kurbo::{Rect, Size};
use craft::imaging::ui::select::SelectPhase;
use craft::theme::variant::Tone;
use craft::ui::bars::{Bar, BarKind, StatusItem, StatusMessage, StatusProgress, StatusReadout, StatusValues};
use craft::ui::contract::{Bind, MemoProps, MemoView, Outbox, Pad, PaneEdge, Props as _, ShellPane, Show as _, ShowContainer as _};
use craft::ui::display::{Elide, Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::runtime::commands::CommandRef;
use craft::ui::text::InvalidZoom;

use super::{PhotocraftApp, chrome_ui};
use crate::state::Tool;

pub(super) mod tool_hint;

// ----------------------------------------------------------------------------- status bar

/// A task's progress as the bar's trailing group shows it: its name, how much is done (`None` while it has reported
/// nothing), the cancel button's label, and why it can't be cancelled.
#[derive(Clone, Debug, PartialEq, MemoProps)]
pub(crate) struct Progress {
    pub label: String,
    pub fraction: Option<f32>,
    pub cancel: Option<String>,
    pub refused: Option<String>,
}

impl Progress {
    fn widget(&self) -> StatusProgress {
        let mut progress = StatusProgress::new(self.label.clone(), self.fraction);
        if let Some(cancel) = &self.cancel {
            progress = progress.cancel(cancel.clone());
        }
        if let Some(refused) = &self.refused {
            progress = progress.cancel_refused(refused.clone());
        }
        progress
    }
}

/// The document readout, active tool instructions, and latest notice.
#[derive(MemoProps)]
struct StatusProps<'a> {
    values: StatusValues,
    item: StatusItem,
    document: Option<Size>,
    compact: bool,
    /// The zoom of the active document's main canvas as its last pass showed it, the one view field the readout shows
    /// (a pan leaves it as it is); a document not yet shown has no readout.
    zoom: Option<f64>,
    pixel: Option<(i32, i32)>,
    selection: Option<(u32, u32)>,
    message: Option<StatusMessage>,
    hint: Option<StatusMessage>,
    out: Outbox<'a, StatusEvent>,
}

/// The selection tool's current footprint, clipped to the active image.
pub(super) fn draft_size(app: &PhotocraftApp) -> Option<(u32, u32)> {
    let tools = &app.canvas_tools.selection;
    let bounds = match app.ui.tool {
        Tool::RectMarquee | Tool::EllipseMarquee | Tool::SingleRowMarquee | Tool::SingleColumnMarquee => match tools.marquee.phase() {
            SelectPhase::Marquee { rect, .. } => rect?,
            _ => return None,
        },
        Tool::Lasso => tools.lasso.outline_bounds()?,
        Tool::PolygonLasso => tools.polygon.outline_bounds()?,
        _ => return None,
    };
    let size = app.session.active()?.doc.size;
    let clipped = bounds.expand().intersect(Rect::new(0.0, 0.0, f64::from(size.width), f64::from(size.height)));
    Some((clipped.width() as u32, clipped.height() as u32))
}

fn selection_size(app: &mut PhotocraftApp) -> Option<(u32, u32)> {
    if let Some(size) = draft_size(app) {
        return Some(size);
    }
    let doc = app.session.active()?.doc.clone();
    let bounds = app.cached_bounds(u64::MAX - doc.id.0, doc.selection.as_ref()?).intersect(&doc.bounds());
    (!bounds.is_empty()).then(|| (bounds.width(), bounds.height()))
}

/// Every input of the status bar's trailing group: the render-path note, the background redraw and the job.
#[derive(MemoProps)]
struct TrailingProps<'a> {
    render_path: Option<StatusMessage>,
    redraw: Option<Progress>,
    job: Option<Progress>,
    out: Outbox<'a, StatusEvent>,
}

/// What a run of the status bar reports.
enum StatusEvent {
    /// The readout's item was picked.
    Item(StatusItem),
    /// The zoom field set the zoom, about the view's centre.
    Zoom(f64),
    /// The zoom field cut an entry to its range.
    InvalidZoom(InvalidZoom),
    /// The job's Cancel was clicked.
    CancelJob,
}

#[derive(MemoProps)]
struct StatusPane<'a> {
    version: u64,
    rect: egui::Rect,
    #[memo_props(covered_by = "version", reason = "the version covers the status readout, hint and progress")]
    app: &'a mut PhotocraftApp,
}

/// Shows the shared status pane at the bottom of the document group, beneath all of its canvases.
pub(super) fn pane(app: &mut PhotocraftApp, ui: &mut egui::Ui, rect: egui::Rect, version: u64) {
    craft::ui::runtime::env::in_room(ui, rect, |ui| {
        MemoView::new("pixelplacer.status", StatusPane { version, rect, app }, |pane: &mut StatusPane<'_>, ui| {
            let slot = ShellPane::new(craft::ui::shell::slots::STATUS).edge(PaneEdge::Bottom).at(pane.rect);
            craft::ui::shell::ShellRegion::chrome(slot).show(ui, |ui, _| status_bar(pane.app, ui));
            ui.expand_to_include_rect(pane.rect);
        }).show(ui);
    });
}

/// The zoom readout, tool hint, notices and background tasks inside the status pane.
pub fn status_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let job = crate::jobs_ui::status_job(app);
    let values = chrome_ui::status_values(app);
    let item = chrome_ui::status_item(&app.ui.chrome);
    let document = app.session.active().map(|st| Size::new(st.doc.size.width as f64, st.doc.size.height as f64));
    let zoom = crate::canvas::active_view(app).map(|view| view.zoom);
    let pixel = super::info::hover_pixel(app);
    let selection = selection_size(app);
    let message =
        (!app.ui.status.is_empty()).then(|| StatusMessage::new(app.ui.status.clone()).tone(if app.ui.status_error { Tone::Warn } else { Tone::Neutral }));
    let hint = tool_hint::message(app, ui);
    let render_path = chrome_ui::render_path_label(app)
        .map(|(label, tip, command)| StatusMessage::new(label).tone(Tone::Warn).command(CommandRef::new(command)).tooltip(tip));
    let redraw = crate::background_redraw::progress(app);
    let progress = job.as_ref().map(|(_, progress)| progress.clone());
    // The bar may run each group more than once in a pass (it measures the trailing group first); each run sends into
    // its group's outbox, and the last of each kind of event applies below.
    let (mut body_sent, mut trailing_sent) = (Vec::new(), Vec::new());
    // The pane clips the bar. Lower the control line by one device pixel under the scrollbar.
    let mut bar = ui.available_rect_before_wrap();
    bar.max.y += 2.0 / ui.ctx().pixels_per_point();
    Bar::new("", BarKind::Status)
        .pad(Pad::None)
        .trailing(|ui, _| {
            let props = TrailingProps { render_path: render_path.clone(), redraw: redraw.clone(), job: progress.clone(), out: Outbox::new(&mut trailing_sent) };
            let _ = MemoView::new("status-bar-trailing", props, trailing_view).show(ui);
        })
        .show_at(ui, bar, |ui, cx| {
            // Leave room for a tool hint and a notice alongside the zoom and information menu.
            let compact = cx.rect.width().min(bar.width()) < 400.0;
            let props = StatusProps { values: values.clone(), item, document, compact, zoom, pixel, selection, message: message.clone(), hint: hint.clone(), out: Outbox::new(&mut body_sent) };
            let _ = MemoView::new("status-bar", props, body_view).show(ui);
        });
    let (mut picked, mut edited, mut invalid_zoom, mut cancelled) = (None, None, None, false);
    for event in body_sent.into_iter().chain(trailing_sent) {
        match event {
            StatusEvent::Item(item) => picked = Some(item),
            StatusEvent::Zoom(new) => edited = Some(new),
            StatusEvent::InvalidZoom(invalid) => invalid_zoom = Some(invalid),
            StatusEvent::CancelJob => cancelled = true,
        }
    }
    if let Some(picked) = picked {
        chrome_ui::set_status_item(&mut app.ui.chrome, picked);
    }
    if let Some(zoom) = edited
        && let Some(i) = app.session.active_index()
    {
        let ppp = app.canvas_ppp();
        app.ui.views[i].set_zoom(zoom, ppp);
    }
    if cancelled && let Some((id, _)) = &job {
        crate::jobs_ui::cancel(app, *id);
    }
    chrome_ui::zoom_alert(app, invalid_zoom);
}

/// The status bar's trailing group, in a row of its own centred down the bar's height, so its members stand on the
/// body's line: the bar's end region lays its children out from its top, and a memoized view's content is a layout
/// room the bar's row does not reach into (#16352).
fn trailing_view(props: &mut TrailingProps<'_>, ui: &mut egui::Ui) {
    let centred = ui.layout().with_cross_align(egui::Align::Center);
    ui.with_layout(centred, |ui| Row::new().show(ui, |ui, _| trailing_members(props, ui)));
}

/// The members of the status bar's trailing group: the render-path note, the background redraw and the job.
fn trailing_members(props: &mut TrailingProps<'_>, ui: &mut egui::Ui) {
    if let Some(shown) = &props.render_path {
        shown.show(ui);
    }
    if let Some(progress) = &props.redraw {
        progress.widget().show(ui);
    }
    if let Some(progress) = &props.job
        && progress.widget().show(ui).cancelled
    {
        props.out.send(StatusEvent::CancelJob);
    }
}

/// The status bar's body, in a row of its own: a memoized view's content is a layout room the bar's row does not reach
/// into, so without it the message would sit at the top of the bar instead of on the readout's line (#16352).
fn body_view(props: &mut StatusProps<'_>, ui: &mut egui::Ui) {
    Row::new().show(ui, |ui, _| body_members(props, ui));
}

fn body_members(props: &mut StatusProps<'_>, ui: &mut egui::Ui) {
    match (props.document, props.zoom) {
        (Some(size), Some(zoom)) => {
            let out = StatusReadout::new(Bind::given(zoom), size, props.item, &props.values)
                .items(&chrome_ui::status_items())
                .compact(props.compact)
                .show(ui);
            pixel_readout(ui, props.pixel, props.selection, size, props.compact);
            if let Some(picked) = out.item {
                props.out.send(StatusEvent::Item(picked));
            }
            if let Some(zoom) = out.zoom_edits.value() {
                props.out.send(StatusEvent::Zoom(*zoom));
            }
            if let Some(invalid) = out.invalid_zoom {
                props.out.send(StatusEvent::InvalidZoom(invalid));
            }
        }
        (Some(_), None) => {}
        (None, _) => {
            StatusMessage::new(tl!("No document")).show(ui);
        }
    }
    // The bar elides from its end. A long filename or error should leave the tool instructions readable.
    for message in [&props.hint, &props.message].into_iter().flatten() {
        message.show(ui);
    }
}

fn pixel_readout(ui: &mut egui::Ui, pixel: Option<(i32, i32)>, selection: Option<(u32, u32)>, document: Size, compact: bool) {
    use craft::ui::style::TypeRole;

    if compact && pixel.is_none() && selection.is_none() {
        return;
    }
    let position = pixel.map_or_else(|| "X —  Y —".to_owned(), |(x, y)| format!("X {x}  Y {y}"));
    let label = match selection {
        Some((w, h)) => format!("{position}   W {w}  H {h}"),
        None => position,
    };
    let mut text = Text::new(label).role(TypeRole::Mono).shade(Shade::Muted).elide(Elide::End);
    if !compact {
        // Keep the tool hint in place as the pointer crosses from one digit to two or more.
        let (w, h) = (document.width as u32, document.height as u32);
        let sample = if selection.is_some() { format!("X {w}  Y {h}   W {w}  H {h}") } else { format!("X {w}  Y {h}") };
        text = text.sample(craft::ui::runtime::env::Label::from(sample));
    }
    text.tooltip("Pointer position and selection size in document pixels").show(ui);
}
