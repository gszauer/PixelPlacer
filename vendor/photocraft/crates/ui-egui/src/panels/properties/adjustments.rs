//! The Adjustments panel: a grid of one-click adjustment layers.

use craft::imaging::ui::adjust::{AdjustmentKind, AdjustmentsPanel};
use serde_json::json;
use std::sync::LazyLock;

use crate::PhotocraftApp;

/// The Adjustments panel body: registered adjustment layers, in the framework's order. A pick adds that
/// adjustment layer; the command brings Properties forward to edit it. The pick is the pass's own
/// click, so a rerun pass of the frame adds no second layer.
pub(crate) fn panel(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    static KINDS: LazyLock<Vec<AdjustmentKind>> = LazyLock::new(|| {
        AdjustmentKind::ALL.into_iter().filter(|kind| photocraft_engine::commands::find(&format!("layer.newAdjustmentLayer.{}", kind.key())).is_some()).collect()
    });
    let Some(kind) = AdjustmentsPanel::new(tl!("Adjustments")).kinds(&KINDS).show(ui).picked else { return };
    let _ = app.run(&format!("layer.newAdjustmentLayer.{}", kind.key()), json!({}));
}
