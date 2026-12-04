//! File › New: the framework's New Document dialog, hosted. This file is the app side: it opens the dialog on the
//! last created settings, carries the colour picker and the saved presets between the dialog and the
//! engine, and runs `file.new` with what Create answers.

use craft::behavior::PixelSize;
use craft::theme::Srgba;
use craft::ui::contract::{Bind, SaveKey};
use craft::ui::dialog::{DialogId, DialogResult, StackDialog};
use craft::ui::patterns::form_dialogs::{
    BackgroundContents, BitDepth, ColorMode as DialogMode, DocumentOptions, DocumentPreset, HostedNewDocument, NewDocumentDialog, PresetCategory, SQUARE_PIXELS,
};
use craft::ui::patterns::presets::{GroupPath, NamedPresetEvent, PresetLibrary};
use craft::ui::runtime::env::UnitKind;
use photocraft_color::ColorMode;
use photocraft_engine::document_preset_cmds::DocumentSettings;
use photocraft_engine::presets::PresetsExt;
use serde_json::{Value, json};

use crate::PhotocraftApp;

/// The SAVED-tier key of the last created settings (without their name): the next New Document opens on them.
pub(crate) const LAST_CREATED: SaveKey = SaveKey::new("photocraft.file.new");

/// The SAVED-tier key of the dialog's place and size.
const WINDOW: SaveKey = SaveKey::new("photocraft.file.new.window");

/// The colour modes the dialog offers, with the engine's mode of each.
const MODES: [(ColorMode, DialogMode); 5] = [
    (ColorMode::Bitmap, DialogMode::Bitmap),
    (ColorMode::Grayscale, DialogMode::Grayscale),
    (ColorMode::Rgb, DialogMode::Rgb),
    (ColorMode::Cmyk, DialogMode::Cmyk),
    (ColorMode::Lab, DialogMode::Lab),
];

const PRESETS: [DocumentPreset; 10] = [
    DocumentPreset::new("full-hd", "Full HD (1920 × 1080 px)", 1920, 1080, 72.0),
    DocumentPreset::new("4k-uhd", "4K UHD (3840 × 2160 px)", 3840, 2160, 72.0),
    DocumentPreset::new("hd-thumbnail", "HD Thumbnail (1280 × 720 px)", 1280, 720, 72.0),
    DocumentPreset::new("square", "Square (1080 × 1080 px)", 1080, 1080, 72.0),
    DocumentPreset::new("vertical", "Vertical (1080 × 1920 px)", 1080, 1920, 72.0),
    DocumentPreset::new("us-letter", "US Letter (8.5 × 11 in)", 2550, 3300, 300.0),
    DocumentPreset::new("iso-a4", "A4 (210 × 297 mm)", 2480, 3508, 300.0),
    DocumentPreset::new("photo-4x6", "Photo (4 × 6 in)", 1200, 1800, 300.0),
    DocumentPreset::new("photo-5x7", "Photo (5 × 7 in)", 1500, 2100, 300.0),
    DocumentPreset::new("photo-8x10", "Photo (8 × 10 in)", 2400, 3000, 300.0),
];

/// Opens File › New on the last created settings and returns the dialog's id.
pub(crate) fn open(app: &mut PhotocraftApp) -> DialogId {
    let mut options = app.new_document_options();
    clear_advanced(&mut options);
    // An image on the clipboard is offered as the Clipboard preset; the dialog opens on it, at its size.
    let clipboard = app.new_document_clipboard();
    let background = app.session.tools.background;
    let background = Srgba::from_rgb_array([background[0], background[1], background[2]]);
    let units = app.session.prefs().units_and_rulers.clone();
    // A resolution that is not a positive finite number leaves the dialog's own default.
    let usable = |ppi: f64| Some(ppi).filter(|ppi| ppi.is_finite() && *ppi > 0.0);
    let (print, screen) = (usable(units.print_resolution), usable(units.screen_resolution));
    let dialog = HostedNewDocument::new(app.ctx(), options, move |options| {
        let mut dialog = NewDocumentDialog::over(Bind::bound(options))
            .classic()
            .background_color(background)
            .categories(vec![PresetCategory::new("presets", "Presets", PRESETS.to_vec())])
            .recent_defaults(Vec::new())
            .remember(WINDOW);
        if let Some(size) = clipboard {
            dialog = dialog.clipboard(size);
        }
        if let Some(ppi) = print {
            dialog = dialog.print_resolution(ppi);
        }
        if let Some(ppi) = screen {
            dialog = dialog.screen_resolution(ppi);
        }
        dialog
    })
    .saved(saved_library(app));
    app.framework.dialogs.open(dialog)
}

/// The dialog's pump (a `TAKERS` row). Each call carries only what the dialog queued since the last one: a colour
/// request, the saved-preset edits and the answer of a closed dialog are each taken once, so a second call in the
/// same frame finds nothing to do.
pub(crate) fn take(app: &mut PhotocraftApp, _ctx: &egui::Context) {
    carry_color(app);
    store_preset_events(app);
    if let Some(DialogResult::Ok(result)) = app.framework.dialogs.take::<HostedNewDocument>() {
        create(app, result.options);
    }
}

/// Opens the colour picker for the dialog's background colour request, and hands the picked colour back.
/// A cancelled picker needs no answer: Background Contents only changes when `set_color` answers.
fn carry_color(app: &mut PhotocraftApp) {
    let Some((id, request)) = app.framework.dialogs.get_mut::<HostedNewDocument>().map(|dialog| (dialog.id(), dialog.pick_color())) else { return };
    if let Some(request) = request {
        crate::color_picker_ui::open_for_request(app, id, request);
    }
    if let Some((key, color)) = crate::color_picker_ui::answer_for(app, id)
        && let Some(dialog) = app.framework.dialogs.get_mut::<HostedNewDocument>()
    {
        dialog.set_color(&key, color);
    }
}

/// Runs the dialog's saved-preset edits on the engine's preset store. The dialog has already applied each to its own
/// library, so a created preset's value is read from it by name.
fn store_preset_events(app: &mut PhotocraftApp) {
    let Some(dialog) = app.framework.dialogs.get_mut::<HostedNewDocument>() else { return };
    let commands: Vec<(&str, Value)> = dialog
        .take_preset_events()
        .into_iter()
        .filter_map(|event| match event {
            NamedPresetEvent::Create { name, .. } => {
                let item = dialog.saved_presets().items().into_iter().find(|item| item.name == name)?;
                Some(("document.presets.save", json!({"name": name, "settings": to_settings(&item.value)})))
            }
            NamedPresetEvent::Delete(name) => Some(("document.presets.delete", json!({"name": name}))),
            NamedPresetEvent::Rename { key, text, .. } => Some(("document.presets.rename", json!({"name": key, "newName": text}))),
            _ => None,
        })
        .collect();
    for (command, params) in commands {
        if let Err(error) = app.run(command, params) {
            app.ui.status = error;
        }
    }
}

/// Older preferences and upstream presets can carry settings the compact form does not offer.
fn clear_advanced(options: &mut DocumentOptions) {
    options.profile = None;
    options.artboard = false;
    SQUARE_PIXELS.clone_into(&mut options.pixel_aspect);
}

/// Creates the document and remembers its settings after the engine accepts it.
fn create(app: &mut PhotocraftApp, mut options: DocumentOptions) {
    clear_advanced(&mut options);
    if let Err(error) = app.run("file.new", create_params(&options)) {
        app.ui.status = error;
        return;
    }
    if let Some(i) = app.session.active_index() {
        app.ui.views[i].place(craft::ui::canvas::ViewCommands::FitOnScreen);
    }
    SQUARE_PIXELS.clone_into(&mut app.ui.view.pixel_aspect);
    let _ = app.run("document.recent.add", json!({"settings": to_settings(&options)}));
    options.name.clear();
    craft::ui::runtime::memory::set_saved_value(app.ctx(), &LAST_CREATED, Some(options));
}

/// The engine's saved document presets as the dialog's library, in the engine's order.
fn saved_library(app: &PhotocraftApp) -> PresetLibrary<DocumentOptions> {
    let mut library = PresetLibrary::new();
    for preset in &app.session.presets().documents {
        let mut options = to_options(&preset.settings);
        options.name.clone_from(&preset.name);
        if library.add(&GroupPath::root(), &preset.name, options).is_err() {
            break;
        }
    }
    library
}

/// The params of `file.new` for what the dialog answered. The display units are not among them.
pub(crate) fn create_params(options: &DocumentOptions) -> Value {
    let mode = MODES.iter().find(|(_, shown)| *shown == options.color_mode).map_or("rgb", |(mode, _)| mode_key(*mode));
    json!({
        "name": options.name,
        "width": options.size.width,
        "height": options.size.height,
        "resolution": options.pixels_per_inch,
        "mode": mode,
        "depth": match options.depth {
            BitDepth::One => 1,
            BitDepth::Sixteen => 16,
            BitDepth::ThirtyTwo => 32,
            _ => 8,
        },
        "background": match options.background {
            BackgroundContents::Black => "black".to_owned(),
            BackgroundContents::BackgroundColor => "backgroundColor".to_owned(),
            BackgroundContents::Transparent => "transparent".to_owned(),
            BackgroundContents::Custom(color) => crate::color_picker_ui::hex(color),
            _ => "white".to_owned(),
        },
    })
}

/// The key of a colour mode in the engine's settings.
fn mode_key(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::Bitmap => "bitmap",
        ColorMode::Grayscale => "gray",
        ColorMode::Cmyk => "cmyk",
        ColorMode::Lab => "lab",
        _ => "rgb",
    }
}

/// The key of a size unit in the engine's settings.
fn unit_key(unit: UnitKind) -> &'static str {
    match unit {
        UnitKind::Inches => "in",
        UnitKind::Centimetres => "cm",
        UnitKind::Millimetres => "mm",
        UnitKind::Points => "pt",
        UnitKind::Picas => "pica",
        _ => "px",
    }
}

/// The settings as `document.presets.save` and `document.recent.add` take them: what `file.new` takes (but the name) plus the display units.
pub(crate) fn to_settings(options: &DocumentOptions) -> Value {
    let mut settings = create_params(options);
    if let Some(fields) = settings.as_object_mut() {
        fields.remove("name");
    }
    settings["unit"] = json!(unit_key(options.unit));
    settings["resolutionUnit"] = json!(if options.resolution_unit == UnitKind::PixelsPerCentimetre { "cm" } else { "in" });
    settings
}

/// The engine's stored settings as the dialog's options, without a name. A stored Background Color that carries its
/// captured colour (a preset saved by an earlier version) becomes that custom colour, so it keeps the colour it had.
#[allow(clippy::field_reassign_with_default)] // `DocumentOptions` is `#[non_exhaustive]`: it cannot be built with a struct expression here.
pub(crate) fn to_options(settings: &DocumentSettings) -> DocumentOptions {
    let mut options = DocumentOptions::default();
    options.size = PixelSize::new(settings.width, settings.height);
    options.pixels_per_inch = f64::from(settings.resolution);
    options.unit = match settings.unit.as_str() {
        "in" => UnitKind::Inches,
        "cm" => UnitKind::Centimetres,
        "mm" => UnitKind::Millimetres,
        "pt" => UnitKind::Points,
        "pica" => UnitKind::Picas,
        _ => UnitKind::Pixels,
    };
    options.resolution_unit = if settings.resolution_unit == "cm" { UnitKind::PixelsPerCentimetre } else { UnitKind::PixelsPerInch };
    options.color_mode = match settings.mode.as_str() {
        "bitmap" => DialogMode::Bitmap,
        "gray" | "grayscale" => DialogMode::Grayscale,
        "cmyk" => DialogMode::Cmyk,
        "lab" => DialogMode::Lab,
        _ => DialogMode::Rgb,
    };
    options.depth = match settings.depth {
        1 => BitDepth::One,
        16 => BitDepth::Sixteen,
        32 => BitDepth::ThirtyTwo,
        _ => BitDepth::Eight,
    };
    options.background = match settings.background.as_str() {
        "black" => BackgroundContents::Black,
        "transparent" => BackgroundContents::Transparent,
        "backgroundColor" => settings.background_color.map_or(BackgroundContents::BackgroundColor, BackgroundContents::Custom),
        "white" => BackgroundContents::White,
        hex => crate::color_picker_ui::parse_hex(hex).map_or(BackgroundContents::White, BackgroundContents::Custom),
    };
    options
}

#[cfg(test)]
mod tests;
