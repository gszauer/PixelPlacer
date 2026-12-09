//! The macOS menu bar, and on Linux the desktop's global menu bar ([`global_menu`]): the same menus as
//! the in-window bar ([`crate::menus::items::model`]), laid out the way the platform's apps have them by
//! [`items::platform_layout`] and handed to craft-menu's platform backend.
//!
//! craft-menu owns the layout, the clash rules, the key equivalents and the driver. This module
//! supplies what is PhotoCraft's: the app name, the translated labels, the shortcuts bound outside
//! the menus and the gate and modal rules ([`crate::menus::menu_gate`]). The menus are laid out again
//! only when the model's bar or the keymap changed.
//!
//! A menu click is a fired command ([`poll`] fires it with `FireSource::Menu`); the runtime's
//! drain runs it like any other fired command, so the menu has no command path of its own.

use craft::menu::{Layout, NativeMenu, Target};
use craft::ui::runtime::commands::{FireSource, fire};
use craft::ui::runtime::windows::WindowHost;

use crate::PhotocraftApp;
use crate::menus::items;

#[cfg(target_os = "linux")]
mod dbusmenu;
#[cfg(target_os = "linux")]
mod global_menu;

/// The name the app menu, Hide and Quit show.
pub const APP_NAME: &str = "PixelPlacer";

/// The layout of the native menus: a Mac menu bar, or the Linux layout the in-window bar has there.
const NATIVE: Target = if cfg!(target_os = "linux") { Target::Linux } else { Target::Mac };

/// [`items::model`]'s menus laid out as a Mac menu bar, in the UI language.
///
/// The one place that lays the model out for macOS: the first install, every re-sync and the tests
/// use it. The model itself is the one menu definition both bars read.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn laid_out(app: &mut PhotocraftApp, ctx: &egui::Context) -> Layout {
    laid_out_for(app, ctx, Target::Mac)
}

fn laid_out_for(app: &mut PhotocraftApp, ctx: &egui::Context, target: Target) -> Layout {
    items::platform_layout(items::model(app, ctx).source(), target, ctx)
}

/// Installs the macOS menu bar; `None` where there is none (every other platform).
#[cfg(target_os = "macos")]
pub fn install(ctx: &egui::Context, app: &mut PhotocraftApp) -> Option<NativeMenu> {
    let layout = laid_out(app, ctx);
    craft::menu::mac::install_with(ctx, &layout.bar, craft::menu::mac::MacOptions::default().window_list(false))
}

/// Exports the menus to the desktop's global menu bar; `None` when that is turned off
/// (`MOONUI_GLOBAL_MENU=0`) or there is no session bus. The in-window bar keeps its menus until a
/// menu bar takes the window ([`in_window`]).
#[cfg(target_os = "linux")]
pub fn install(ctx: &egui::Context, _app: &mut PhotocraftApp) -> Option<NativeMenu> {
    global_menu::GlobalMenu::start(ctx).map(|menu| NativeMenu::new(Box::new(menu)))
}

/// Installs the native menus; `None` where there are none (Windows and the web).
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn install(_ctx: &egui::Context, _app: &mut PhotocraftApp) -> Option<NativeMenu> {
    None
}

/// Whether the window shows its own menus: without a native menu, and on Linux while no desktop menu bar
/// has the window (none running, or the shell restarting).
pub fn in_window(app: &PhotocraftApp) -> bool {
    app.services.native_menu.is_none() || !shell_shows()
}

#[cfg(target_os = "linux")]
fn shell_shows() -> bool {
    global_menu::shown()
}

#[cfg(not(target_os = "linux"))]
fn shell_shows() -> bool {
    true
}

/// Before the frame: reads the menu's events and fires the clicks the gate allows into the runtime.
/// Key equivalents reach egui as key presses inside craft-menu's driver.
pub fn poll(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let Some(native) = app.services.native_menu.as_mut() else { return };
    native.poll(ctx);
    for command in native.take_clicks(ctx) {
        fire(ctx, command, FireSource::Menu);
    }
}

/// Once per frame after the pass: sets what may run from the menus and brings the menus up to date
/// when what they show changed: the model's bar (its revision) or the keymap whose keys the layout
/// gives way to.
pub fn sync(app: &mut PhotocraftApp, ctx: &egui::Context) {
    // Taken out for the pass: the layout borrows the whole app.
    let Some(mut native) = app.services.native_menu.take() else { return };
    let (gate, rules) = crate::menus::menu_gate(app);
    native.set_gate(gate.text_editing(WindowHost::of(ctx).typing()));
    native.set_modal_rules(rules);
    let shown = (items::model(app, ctx).bar.revision(), app.framework.keymap_inputs());
    for c in native.sync_with(&shown, || laid_out_for(app, ctx, NATIVE)) {
        log::info!("menu: {} is {} on macOS and {} in PixelPlacer; {}", c.shortcut.portable(), c.system, c.command.id, c.resolution);
    }
    app.services.native_menu = Some(native);
}

#[cfg(test)]
mod tests;
