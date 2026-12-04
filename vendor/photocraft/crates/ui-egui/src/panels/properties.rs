//! The Properties panel: an `Inspector` over the active layer (or the document), whose body is the
//! controls for the document or active layer.

use craft::behavior::IconId;
use craft::ui::buttons::Button;
use craft::ui::choice::Switch;
use craft::ui::contract::{Bind, Props as _, Show as _, Sizing, clicked};
use craft::ui::patterns::panels::Inspector;
use craft::ui::primitives::IconSpec;

use photocraft_doc::{Layer, LayerContent, LayerId};
use serde_json::json;

use crate::PhotocraftApp;

pub(super) mod adjustments;

/// Icon for a layer kind (the same glyphs as the Layers panel's kind filter).
fn kind_icon(content: &LayerContent) -> &'static str {
    match content {
        LayerContent::Adjustment(_) => "adjustments",
        LayerContent::Group(_) => "folder",
        LayerContent::Fill(_) => "paint-bucket",
        LayerContent::Text(_) => "type",
        LayerContent::Shape(_) => "vector-shape",
        LayerContent::Smart(_) => "app-window",
        LayerContent::Raster(_) => "image",
    }
}

/// "Text Layer", "Curves", "Artboard"…
fn kind_label(layer: &Layer) -> String {
    if layer.frame.is_some() {
        return tl!("Frame").into();
    }
    match &layer.content {
        LayerContent::Adjustment(a) => a.label().to_string(),
        LayerContent::Group(g) if g.artboard.is_some() => "Artboard".to_string(),
        other => format!("{} Layer", photocraft_engine::layer_kind_label(other)),
    }
}

/// The inspector keeps field edits scoped to the selected document and layer.
pub(super) fn panel(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    // A run that shows no adjustment layer's controls ends the Reset session kept (`PhotocraftApp::properties_hidden`).
    // What the run shows decides, not whether the controls' code ran: a pass that reuses the inspector's measurement
    // runs none of its content.
    if !body(app, ui) {
        app.properties_hidden = app.properties_hidden.saturating_add(2);
    }
}

/// The panel's inspector; whether it shows an adjustment layer's controls.
fn body(app: &mut PhotocraftApp, ui: &mut egui::Ui) -> bool {
    let inspector = Inspector::new(tl!("Properties")).empty(tl!("No properties"));
    let Some(st) = app.session.active() else {
        inspector.show(ui, |_, _| {});
        return false;
    };
    let doc = st.doc.clone();
    let active = st.active_layer;
    let target = (doc.id, active, app.ui.properties_layer);
    let layer = if crate::doc_props_ui::shows_document(&doc, active) { None } else { active.and_then(|id| doc.layer(id)) };
    let inspector = inspector.target(target);
    let inspector = match layer {
        Some(l) => inspector.header(l.name.clone()).icon(IconSpec::svg(IconId::new(kind_icon(&l.content)))).kind(tl!(&kind_label(l)).to_string()),
        None => inspector.header(tl!("Document")).icon(IconSpec::svg(IconId::new("file"))),
    };
    inspector.show(ui, |ui, _| match layer {
        Some(layer) => layer_body(app, ui, layer),
        None => crate::doc_props_ui::properties(app, ui),
    });
    layer.is_some_and(|l| matches!(l.content, LayerContent::Adjustment(_)))
}

/// The controls of the active layer by kind. A frame comes before the kind sections.
fn layer_body(app: &mut PhotocraftApp, ui: &mut egui::Ui, layer: &Layer) {
    if let LayerContent::Adjustment(adj) = &layer.content {
        adjustment_controls(app, ui, layer.id, adj);
    } else if layer.artboard().is_some() {
        crate::artboard_ui::properties(app, ui, layer);
    } else if layer.frame.is_some() {
        crate::frame_tool::properties(app, ui, layer);
    } else {
        crate::layer_props_ui::properties(app, ui, layer);
    }
}

/// The adjustment editor, visibility toggle and reset button.
fn adjustment_controls(app: &mut PhotocraftApp, ui: &mut egui::Ui, id: LayerId, adj: &photocraft_doc::Adjustment) {
    crate::adjust_editors::layer_editor(app, ui, id, adj);
    ui.add_space(6.0);
    if let Some(visible) = app.session.active().and_then(|st| st.doc.layer(id)).map(|l| l.visible)
        && let Some(&on) = Switch::new(Bind::given(visible)).label(tl!("Adjustment visible")).show(ui).events.committed()
    {
        let _ = app.run("layer.setProps", json!({"layer": id.0, "visible": on}));
    }
    ui.add_space(6.0);
    if clicked(&Button::new(tl!("Reset to defaults")).sizing(Sizing::FillWidth).show(ui)) {
        // Photoshop's two-step Reset where measured (Color Balance), else the defaults.
        let params = crate::adjust_editors::layer_reset(app, id, adj);
        let _ = app.run("layer.setAdjustment", params);
        app.live_adjust = None;
    }
}
