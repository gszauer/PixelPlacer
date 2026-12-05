//! The empty workspace below the menu bar.

use craft::behavior::IconId;
use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::contract::{Gap, LeastWidth, Pad, Props as _, RowAlign, Show as _, ShowContainer as _};
use craft::ui::display::Icon;
use craft::ui::layout_components::Row;
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::env::Env;

use super::PhotocraftApp;

pub(super) fn start_screen(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let mut command = None;
    Row::new().fill_width().align(RowAlign::Center).pad(Pad::Control).gap(Gap::Inline).show(ui, |ui, _| {
        if Button::new(tl!("New")).least_width(LeastWidth::DialogButton).variant(Variant::PRIMARY).show(ui).clicked() {
            command = Some("file.new");
        }
        if Button::new(tl!("Open")).least_width(LeastWidth::DialogButton).show(ui).clicked() {
            command = Some("file.open");
        }
        if app.session.active().is_some() && Button::new(tl!("Back to document")).show(ui).clicked() {
            command = Some("window.home");
        }
    });

    let area = ui.available_rect_before_wrap();
    let hint = Button::new(tl!("Drop an image or PSD anywhere to open it.")).variant(Variant::GHOST);
    if hint.show_at(ui, area).clicked() {
        command = Some("file.open");
    }
    let env = Env::of(ui);
    let side = env.tokens.size.icon.lg * 2.0;
    let offset = (side + env.tokens.typography.label.line_height) / 2.0 + env.tokens.space.gap.stack;
    let icon = egui::Rect::from_center_size(area.center() - egui::vec2(0.0, offset), egui::Vec2::splat(side));
    if area.contains_rect(icon) {
        Icon::new(IconSpec::svg(IconId::new("image"))).show_at(ui, icon);
    }
    if let Some(id) = command && let Err(err) = crate::menus::invoke(app, ui.ctx(), id, serde_json::json!({})) {
        app.ui.status = err;
        app.ui.status_error = true;
    }
}

/// Toggles the empty workspace over open documents for the Home command.
pub(crate) fn toggle_home(app: &mut PhotocraftApp) {
    let documents = app.session.documents().len();
    if documents == 0 {
        return;
    }
    let up = app.ui.chrome.shows_home(documents);
    app.ui.chrome.home = if up { None } else { Some(documents) };
}

#[cfg(test)]
#[path = "start_screen/tests.rs"]
mod tests;
