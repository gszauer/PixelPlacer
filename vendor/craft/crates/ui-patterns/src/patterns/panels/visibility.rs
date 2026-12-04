use std::sync::Once;

use craft_behavior::{ColumnKey, IconId};
use craft_ui::list::{ToggleCell, ToggleFace, ToggleState};
use craft_ui::primitives::{AppIcons, register_app_icons};
use craft_ui::runtime::env::Label;

/// The closed eyelid used by visibility controls.
pub fn closed_eye_icon() -> IconId {
    const NAME: &str = "eye-closed";
    static ICONS: AppIcons = AppIcons::new("visibility", Some(2.0), &[(NAME, include_bytes!("eye-closed.svg"))]);
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| register_app_icons(&ICONS));
    IconId::new(NAME)
}

/// A visibility toggle that shows its current state even when the pointer is elsewhere.
pub fn visibility_cell(column: ColumnKey, on_icon: &'static str, visible: bool, name: Label) -> ToggleCell {
    let face = ToggleFace::icons(IconId::new(on_icon), closed_eye_icon());
    ToggleCell::new(column, face, ToggleState::of(visible), name).always_visible()
}
