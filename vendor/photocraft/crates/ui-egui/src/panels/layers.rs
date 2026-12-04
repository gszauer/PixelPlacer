use craft::theme::variant::Tone;
use craft::ui::contract::Show as _;
use craft::ui::menu::MenuRow;
use craft::ui::notices::{Notice, NoticeLayout};

use super::{BlendMode, LayerId, PhotocraftApp};

// ----------------------------------------------------------------------------- layers

/// The Layers panel's blend modes: Photoshop's, plus the layer's own Paint.NET mode when it has one
/// (an imported `.pdn`), so the menu matches Photoshop's for every other layer.
pub(crate) fn blend_options(groups: bool, current: BlendMode) -> Vec<(BlendMode, &'static str)> {
    let own = Some(current).filter(|m| !m.has_psd_equivalent());
    std::iter::once(BlendMode::PassThrough).filter(|_| groups).chain(BlendMode::LAYER_MODES).chain(own).map(|m| (m, m.label())).collect()
}

pub(super) fn layers(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    use craft::layers::ui::panel::LayersPanel;
    use craft::layers::ui::thumbs::LayerThumb;
    use craft::ui::contract::Bind;
    use craft::ui::primitives::textures::{ThumbnailOptions, Thumbnails};

    use super::layers_tree::{self, PhotoThumbs};

    // A Move-way pick of a layer opens its groups only when the Move option says so (#11381).
    let reveal = app.pending_reveal;
    let ctx = ui.ctx().clone();
    // Thumbnail Contents is the clip preference alone, so the panel reads it each pass.
    app.ui.layers_settings.options.thumbnail_contents = crate::layers_panel_ui::thumbnail_contents(app);
    let Some(st) = app.session.active_tracked() else {
        layers_tree::no_model(app);
        let _ = Notice::new(Tone::Neutral, tl!("No document")).layout(NoticeLayout::Centred).show(ui);
        return;
    };
    // While the drag shows another document, its rows take no drop.
    let foreign = crate::layer_transfer::source(app, &ctx).is_some_and(|source| source != st.doc.id);
    let settings = &app.ui.layers_settings;
    // The tree borrows the app for the pass, so the filter is bound through a copy and stored back after it.
    let mut filter = app.ui.layer_filter.clone();
    let before = filter.clone();
    let picked = crate::smart_ui::selected(&app.smart_filter_picks, &st.doc, st.active_layer);
    let model = layers_tree::model(app, st, &filter, foreign, picked);
    let Some(tree) = &*model else { return };
    let thumbs = Thumbnails::<LayerThumb<LayerId>>::in_context(&ctx, "photocraft-layer-thumbs", ThumbnailOptions::new());
    let source = PhotoThumbs::new(app, &st.doc);
    use craft::layers::ui::tree::LayerTree as _;
    let footer_state = tree.footer();
    let mut footer_events = Vec::new();
    let mut duplicate = false;
    let mut command = None;
    let mut text = false;
    let mut panel = LayersPanel::new(tree)
        .filter_bar(false)
        .footer(|ui| {
            use craft::behavior::IconId;
            use craft::layers::ui::panel::{LayersEvent, LayersFooterAction};
            use craft::ui::contract::{PopupKind, Trigger};
            use craft::ui::menu::Menu;
            use craft::ui::primitives::IconSpec;
            use craft::ui::sections::{FooterAction, FooterBar};
            let button = |icon, name| FooterAction::new(IconSpec::svg(IconId::new(icon)), name);
            let output = FooterBar::actions([
                button("trash", "Delete layer").enabled(footer_state.delete_enabled), button("copy", "Duplicate layer"),
                button("new_layer", "New pixel layer"), button("type", "New editable text layer"),
                button("adjustment_layer", "New adjustment layer").popup(PopupKind::Menu),
                button("fx", "Layer styles").popup(PopupKind::Menu),
            ]).compact().show_footer(ui);
            match output.picked {
                Some(0) => command = Some(("layer.delete", serde_json::json!({"__trash": !output.mods.alt}))),
                Some(1) => duplicate = true,
                Some(2) => {
                    let params = if output.mods.alt {
                        serde_json::Value::Null
                    } else {
                        let position = if output.mods.cmd { "below" } else { "above" };
                        serde_json::json!({ "position": position })
                    };
                    command = Some((crate::new_layer_ui::COMMAND, params));
                }
                Some(3) => text = true,
                _ => {}
            }
            if let Some(choice) = Menu::new("New adjustment layer").opened_by(&output.responses[4], Trigger::Press).pick(ui, &footer_state.adjustment_menu).picked {
                footer_events.push(LayersEvent::Footer(LayersFooterAction::Adjustment(choice)));
            }
            if let Some(choice) = Menu::new("Layer styles").opened_by(&output.responses[5], Trigger::Press).pick(ui, &footer_state.style_menu).picked {
                footer_events.push(LayersEvent::Footer(LayersFooterAction::Style(choice)));
            }
        })
        .settings(settings)
        .thumbnails(&thumbs, &source)
        .filter(Bind::bound(&mut filter))
        .row_menu(|target| layers_tree::row_menu(app, tree, target).into_iter().map(MenuRow::from).collect())
        .document(st.doc.id);
    if let Some((id, groups)) = reveal {
        panel = panel.reveal(id, groups);
    }
    if let Some(key) = crate::shortcuts::chord(app, "layer.hideLayers") {
        panel = panel.visibility_key(key);
    }
    if app.find_layers_focus {
        panel = panel.focus_filter_name();
    }
    if let Some(id) = app.layers_rename {
        panel = panel.start_rename(id);
    }
    // Keep the normal inset around the layer controls and let the action row meet the bottom of its dock.
    let pad = craft::ui::runtime::env::Env::of(ui).tokens.space.pad.regular;
    let mut room = ui.available_rect_before_wrap().shrink2(egui::vec2(pad, 0.0));
    room.min.y = (room.top() + pad).min(room.bottom());
    let out = craft::ui::runtime::env::in_room(ui, room, |ui| panel.show(ui));
    if out.requests_taken {
        crate::layer_reveal::take(app);
        app.find_layers_focus = false;
        app.layers_rename = None;
    }
    if filter != before {
        app.ui.layer_filter = filter;
    }
    if out.hovered.is_some() {
        app.hover_layer = out.hovered;
    }
    // Preview on Canvas When Reordering Layers: the move the release would make.
    match out.drop_preview.as_ref().filter(|_| app.ui.layers_settings.options.preview_on_canvas_when_reordering) {
        Some(mv) => crate::layers_panel_ui::preview_reorder(app, &super::layers_events::move_params(mv)),
        None => app.reorder_preview = None,
    }
    super::layers_events::apply_layers_events(app, &ctx, out.events);
    super::layers_events::apply_layers_events(app, &ctx, footer_events);
    if let Some((id,params)) = command { let _ = crate::menus::invoke(app, &ctx, id, params); }
    if duplicate { let _ = app.run("layer.duplicate", serde_json::json!({})); }
    if text { let _ = crate::menus::invoke(app, &ctx, "type.create", serde_json::Value::Null); }
}
