//! The options bar's members of the Move, Eyedropper, Zoom, Rotate View and Hand tools.

use craft::behavior::{CanvasView, IconId};
use craft::ui::buttons::Button;
use craft::ui::canvas::{CanvasWords, NavigateBar, NavigationOptions, ViewCommands};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Gap, Props as _, Show as _, ShowContainer as _, bind_tracked};
use craft::ui::display::Divider;
use craft::ui::layout_components::Row;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Env;
use craft::ui::text::ZoomField;

use super::check;
use super::icon_modes::IconModes;
use crate::PhotocraftApp;
use crate::state::Tool;

/// The members of the active tool when it is one of the navigation tools.
pub(super) fn members(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    match app.ui.tool {
        Tool::Move => move_members(app, ui),
        Tool::Eyedropper => crate::eyedropper_ui::options(app, ui),
        Tool::Hand => {
            Row::new().gap(Gap::Item).show(ui, |ui, _| view_buttons(ui, &Env::of(ui).words::<CanvasWords>()));
        }
        Tool::Zoom | Tool::RotateView => view_members(app, ui),
        _ => {}
    }
}

/// Settings, selection and transform controls, then the alignment buttons.
fn move_members(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    crate::align_bar::settings(app, ui);
    let targets = [Entry::new("group".to_owned(), tl!("Group").to_owned()), Entry::new("layer".to_owned(), tl!("Layer").to_owned())];
    Row::new().gap(Gap::Tight).show(ui, |ui, _| {
        let (auto_select, target) = bind_tracked!(app.ui.tool_options => move_auto_select, move_target);
        check(ui, tl!("Auto-Select:"), auto_select);
        Select::new(tl!("Auto-Select:").to_owned(), target, &targets).show(ui);
    });
    check(ui, tl!("Show Controls"), bind_tracked!(app.ui.tool_options => move_show_transform));
    Divider::vertical().show(ui);
    crate::align_bar::show(ui);
}

/// The navigation choices the bar edits: the preferences and the tools' own options, as the framework's
/// [`NavigationOptions`].
fn navigation_options(app: &PhotocraftApp) -> NavigationOptions {
    let general = &app.session.prefs().general;
    let mut options = NavigationOptions::default();
    options.zoom_resizes_windows = general.zoom_resizes_windows;
    options.animated_zoom = general.animated_zoom;
    options.scrubby_zoom = app.ui.tool_options.zoom_scrubby;
    options
}

/// The Zoom and Rotate View options. The bar edits a copy of the active document's view,
/// which goes back to the document when a field changed it. Its 100 %, Fit Screen and Fill Screen buttons are view
/// commands the canvas runs.
fn view_members(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let tool = app.ui.tool;
    let mut options = navigation_options(app);
    let before = options;
    if let Some(index) = app.session.active_index()
        && let Some(mut view) = crate::canvas::document_display::active_view(app)
    {
        if tool == Tool::Zoom {
            zoom_members(app, ui, index, view, &mut options);
        } else {
            let shown = NavigateBar::rotate_view(Bind::bound(&mut view)).show(ui);
            if !shown.view.is_empty() {
                write_view(app, index, &view);
            }
        }
    }
    if options != before {
        app.ui.tool_options.zoom_scrubby = options.scrubby_zoom;
        // Resize Windows to Fit is Preferences › Zoom Resizes Windows itself, as in Photoshop: one setting, shown in
        // both places and applied by `canvas/document_windows.rs`.
        if options.zoom_resizes_windows != before.zoom_resizes_windows {
            app.session.prefs.edit(|p| p.general.zoom_resizes_windows = options.zoom_resizes_windows);
        }
    }
}

fn zoom_members(app: &mut PhotocraftApp, ui: &mut egui::Ui, index: usize, view: CanvasView, options: &mut NavigationOptions) {
    let words = Env::of(ui).words::<CanvasWords>();
    let directions = [
        Entry::new(true, words.navigate_zoom_in.clone()).icon(IconId::new("zoom_in")),
        Entry::new(false, words.navigate_zoom_out.clone()).icon(IconId::new("zoom_out")),
    ];
    let document = crate::canvas::view_target(app, index).document;
    let row = Row::new().gap(Gap::Item).show(ui, |ui, _| {
        IconModes::new(words.navigate_direction.clone(), bind_tracked!(app.ui.tool_options => zoom_in), &directions).show(ui);
        let field = ZoomField::new(words.navigate_zoom.clone(), Some(view), document).stepper(true).show(ui);
        Divider::vertical().show(ui);
        Checkbox::new(Bind::bound(&mut options.zoom_resizes_windows)).label(words.navigate_resize_windows.clone()).show(ui);
        Checkbox::new(Bind::bound(&mut options.scrubby_zoom)).label(words.navigate_scrubby_zoom.clone()).show(ui);
        Divider::vertical().show(ui);
        view_buttons(ui, &words);
        field
    });
    if let Some(field) = row.inner {
        crate::chrome_ui::zoom_alert(app, field.invalid_zoom);
        if let Some(view) = field.view.landed() {
            write_view(app, index, view);
        }
    }
}

fn view_buttons(ui: &mut egui::Ui, words: &CanvasWords) {
    Button::command(ViewCommands::ActualPixels).show(ui);
    Button::command(ViewCommands::FitOnScreen).label(words.navigate_fit_screen.clone()).show(ui);
    Button::command(ViewCommands::FillScreen).label(words.navigate_fill_screen.clone()).show(ui);
}

/// Gives document `index` the bar's `view` when a field edited it this pass.
fn write_view(app: &mut PhotocraftApp, index: usize, view: &CanvasView) {
    let ppp = app.canvas_ppp();
    if let Some(v) = app.ui.views.get_mut(index) {
        v.set_from(view, ppp);
    }
}
