use photocraft_engine::presets::PresetsExt;

use crate::{PhotocraftApp, state::Tool};

/// The active tool's next action. The status slot also uses this text as its replay key so a
/// gesture on the canvas can change the instructions without a tool switch or a history entry.
pub(in crate::panels) fn template(app: &PhotocraftApp) -> Option<&'static str> {
    app.session.active()?;
    if app.ui.transform.is_some() {
        return Some("Drag a handle to transform. Press {enter} to apply or Esc to cancel.");
    }
    let options = &app.ui.tool_options;
    Some(match app.ui.tool {
        Tool::Move if options.move_show_transform => "Drag to move. Drag a corner handle to resize.",
        Tool::Move => "Drag to move the selected layer or pixels.",
        Tool::RectMarquee if options.marquee_style == "fixedSize" => "Click to place a rectangular selection at the specified size.",
        Tool::EllipseMarquee if options.marquee_style == "fixedSize" => "Click to place an elliptical selection at the specified size.",
        Tool::RectMarquee => "Drag to make a rectangular selection.",
        Tool::EllipseMarquee => "Drag to make an elliptical selection.",
        Tool::MagneticLasso if app.canvas_tools.selection.outline_open() => "Click the first point or press {enter} to close. {delete} removes a point. Esc cancels.",
        Tool::Lasso | Tool::PolygonLasso if app.canvas_tools.selection.outline_open() => "Click the first point or press {enter} to close. Esc cancels.",
        Tool::Lasso => "Drag around an area to select it. Hold {alt} for straight segments.",
        Tool::PolygonLasso => "Click to place the first corner, then click each corner in turn.",
        Tool::MagicWand => "Click to select similar colors. Increase Tolerance to include more shades.",
        Tool::Crop if app.canvas_tools.crop.tool.straighten_armed() => "Drag along an edge that should be horizontal or vertical.",
        Tool::Crop if crate::crop_ui::bar::commits_shown(app) => "Drag a handle to adjust the crop. Press {enter} to crop or Esc to cancel.",
        Tool::Crop => "Drag to frame the area you want to keep.",
        Tool::Eyedropper => "Click to sample the foreground color. {alt}-click for the background color.",
        Tool::Brush => "Drag to paint. {alt}-click to sample a color.",
        Tool::Pencil => "Drag to draw a hard-edged stroke. {alt}-click to sample a color.",
        Tool::CloneStamp if app.session.presets().clone.active().source.is_none() => "{alt}-click to set the clone source, then drag to paint from it.",
        Tool::CloneStamp => "Drag to paint from the clone source. {alt}-click to pick a new source.",
        Tool::Eraser => "Drag over the pixels you want to erase.",
        Tool::Gradient if options.gradient_classic => "Drag from the start of the gradient to its end.",
        Tool::Gradient => "Drag to draw a gradient. Drag either end to adjust it.",
        Tool::PaintBucket => "Click to fill similar colors with the foreground color. Turn on Contiguous to fill only touching pixels.",
        Tool::Smudge => "Drag through a color to smear it in the direction of your stroke.",
        Tool::Dodge => "Brush over an area to lighten it. Exposure controls the strength.",
        Tool::Burn => "Brush over an area to darken it. Exposure controls the strength.",
        Tool::Type if app.ui.text_edit.is_some() => "Type to edit the text. Press {commit} to finish.",
        Tool::Type => "Click to start typing, or drag to draw a text box.",
        Tool::Rectangle => "Drag to draw a rectangle. Hold Shift for a square.",
        Tool::EllipseShape => "Drag to draw an ellipse. Hold Shift for a circle.",
        Tool::Line => "Drag from the start of the line to its end. Choose arrowheads in the tool options.",
        Tool::Hand => "Drag to pan the canvas.",
        Tool::Zoom if options.zoom_in => "Click to zoom in. {alt}-click to zoom out.",
        Tool::Zoom => "Click to zoom out. {alt}-click to zoom in.",
        _ => return None,
    })
}

pub(super) fn message(app: &PhotocraftApp, ui: &egui::Ui) -> Option<craft::ui::bars::StatusMessage> {
    let template = template(app)?;
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let keys = if mac {
        [("alt", "Option"), ("enter", "Return"), ("delete", "Delete"), ("commit", "⌘ Return")]
    } else {
        [("alt", "Alt"), ("enter", "Enter"), ("delete", "Backspace"), ("commit", "Ctrl+Enter")]
    };
    Some(craft::ui::bars::StatusMessage::new(crate::i18n::fmt(tl!(template), &keys)))
}
