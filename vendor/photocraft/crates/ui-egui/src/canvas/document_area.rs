//! The central document workspace. Each leaf of its split tree owns a tab strip and one visible canvas.

use std::cell::RefCell;

use craft::behavior::DockSide;
use craft::behavior::dock::{Action, DockPlacement, Layout, Node};
use craft::ui::contract::{Bind, ListDrag, Props as _, ShowContainer as _, SizeLimits};
use craft::ui::docking::{Arranged, DockRegion, SplitArea, SplitFramesCx, tree::FrameRules};
use craft::ui::runtime::{drag, env::in_room, pointer};
use craft::ui::shell::CanvasPanel;
use egui::{Pos2, Rect};
use photocraft_doc::DocId;

use super::document_display::CanvasHost;
use super::start_screen::start_screen;
use super::tabs::{self, DocTab, document_index};
use super::textures::retain_gpu_documents;
use super::{PhotocraftApp, canvas_view};

/// The canvas panel with the tab strip and the document, or the Home screen; then drops layers dragged onto another
/// document (`layer_transfer`). The tabs and documents are a memoized view keyed by `region_versions::canvas`, and the
/// dock's column around the area replays with that version too: the app work every pass needs ([`each_pass`]) runs
/// outside both, before the window's body.
pub fn document_area(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    // Files the OS drops on the main window outside the tab strip: the Home screen has no other target (#16588).
    let dropped = super::window_drop::take(ui, ui.max_rect());
    if crate::jobs_ui::batch_preview(app, ui) {
        app.document_panes.clear();
        // It replaces the canvas too: a file dropped where the canvas was opens, not into the hidden document.
        app.drop_canvas_rect = None;
        app.ui.task_bar_shown = None;
    } else {
        crate::distort_ui::drop_foreign(app, ui.ctx());
        crate::layer_transfer::prepare(app, ui.ctx());
        if app.home_screen_up() {
            app.document_panes.clear();
            app.drop_canvas_rect = None;
            app.ui.task_bar_shown = None;
            start_screen(app, ui);
        } else {
            crate::panels::region_versions::show_canvas(app, ui, documents);
        }
        crate::layer_transfer::finish(app, ui.ctx());
        // The Shift+Alt+right-click HUD Color Picker (#6098), while its gesture is held.
        crate::color_hud::show(app, ui);
    }
    if let Some(files) = dropped {
        super::window_drop::open(app, ui.ctx(), files);
    }
}

/// The document area's work of every pass, which the window's body runs before the dock: the GPU canvas's documents
/// and their texture budget, a Content-Aware Scale step, the blocks background redraws landed, the tablet settings, and
/// what a tool switch or a layer switch leaves behind (a pending crop, a Properties eyedropper). A replayed view or dock
/// column runs none of its own code, so none of this lives in them. A Batch preview in place of the documents
/// ([`crate::jobs_ui::batch_preview`]) holds all of it back.
pub(crate) fn each_pass(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if crate::jobs_ui::batch_preview_key(app).is_some() {
        return;
    }
    retain_gpu_documents(app);
    publish_shown(app);
    crate::cas_transform::tick(app, ctx);
    crate::background_redraw::poll_all(app);
    // Pen pressure/tilt for the tools' events (mouse = 1.0), unless Preferences › Tools › Use Tablet Pressure is off;
    // the pen's eraser end selects the Eraser.
    app.stylus.use_pressure = app.session.prefs().tools.use_tablet_pressure;
    let curve = app.session.prefs().tools.pressure_curve.clone();
    app.stylus.set_pressure_curve(&curve);
    crate::stylus::Stylus::sync_eraser_tool(app);
    // A Properties Levels/Curves eyedropper left behind by a tool or layer switch is dropped.
    crate::layer_picker::prune(app);
    // A crop left pending when another tool was picked is applied or dropped.
    crate::crop_ui::each_pass(app);
}

/// Visible canvases for hit testing, external file drops and layer transfers.
pub(crate) fn arranged_cells(app: &PhotocraftApp, _: Rect) -> Option<Vec<(usize, Rect)>> {
    (app.document_panes.len() > 1).then(|| app.document_panes.iter().filter_map(|(id, _, rect)| Some((document_index(app, *id)?, *rect))).collect())
}

pub(crate) fn publish_shown(app: &PhotocraftApp) {
    let Some(gpu) = &app.gpu else { return };
    let layout = &app.ui.document_layout;
    let mut shown = Vec::new();
    for d in app.session.documents() {
        if layout
            .place(&d.doc.id)
            .and_then(|place| layout.node_of(&place))
            .is_some_and(|node| matches!(node, Node::Tabs { panels, active, .. } if panels.get(*active) == Some(&d.doc.id)))
        {
            shown.push((d.doc.id.0, gpu.canvas_bytes(&d.doc)));
        }
    }
    gpu.show_documents(&shown);
}

pub(crate) fn apply_arranged(app: &mut PhotocraftApp, arranged: Arranged) {
    if arranged == Arranged::Windows {
        super::document_windows::restore_groups(app);
    }
}

fn documents(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    app.drop_canvas_rect = None;
    app.ui.task_bar_shown = None;
    let layout = app.ui.document_layout.clone();
    let mut panes = Vec::new();
    if matches!(layout.root, Some(Node::Split { .. })) {
        let rules = FrameRules::new(&|_| SizeLimits::at_least(egui::vec2(96.0, 64.0)));
        let revision = crate::panels::region_versions::serialized(&layout);
        let area = SplitArea::new(tl!("Documents"), Bind::given(layout.clone()), rules, revision.into())
            .id_salt("document splits")
            .divider_label(tl!("Resize document panes"))
            .show(ui, |ui, body| {
                panes.clear();
                for (i, (anchor, rect)) in body.group_frames::<DocId>().into_iter().enumerate() {
                    let Some(Node::Tabs { panels, active, .. }) = layout.place(&anchor).and_then(|place| layout.node_of(&place)) else { continue };
                    ui.push_id(("document pane", i), |ui| {
                        in_room(ui, rect, |ui| {
                            if let Some(cell) = pane(app, ui, panels, panels.get(*active).copied()) {
                                panes.push(cell);
                            }
                        })
                    });
                }
            });
        if let Some(resized) = area.output.edit.events.landed() {
            app.ui.document_layout = resized.clone();
        }
    } else {
        let ids = layout.panels().into_iter().copied().collect::<Vec<_>>();
        let active = app.session.active().map(|s| s.doc.id);
        if let Some(cell) = pane(app, ui, &ids, active) {
            panes.push(cell);
        }
    }
    app.drop_canvas_rect = panes.iter().map(|(_, _, rect)| *rect).reduce(|a, b| a.union(b));
    app.document_panes = panes;
    publish_shown(app);
}

fn pane(app: &mut PhotocraftApp, ui: &mut egui::Ui, ids: &[DocId], selected: Option<DocId>) -> Option<(DocId, Rect, Rect)> {
    let focused = app.session.active().is_none_or(|doc| ids.contains(&doc.doc.id));
    let opening = focused && !app.jobs.opens.is_empty();
    let large = app.session.prefs().workspace.large_tabs;
    let shared = RefCell::new(&mut *app);
    let panel = CanvasPanel::new().tabs(|ui, cx| tabs::strip(&mut shared.borrow_mut(), ui, cx, ids, selected, focused)).large_tabs(large).opening(opening);
    let mut shown = None;
    let out = panel.show(ui, |ui, cx| {
        let app = &mut **shared.borrow_mut();
        let active = app.session.active().map(|doc| doc.doc.id);
        let id = active.filter(|d| ids.contains(d)).or(selected);
        if focused && let Some(job) = app.jobs.focus.or_else(|| active.is_none().then(|| app.jobs.opens.last().map(|o| o.job)).flatten()) {
            crate::jobs_ui::open_card(app, ui, job);
            return;
        }
        let Some((id, idx)) = id.and_then(|id| Some((id, document_index(app, id)?))) else { return };
        let rect = cx.rect;
        if let Some(p) = pointer::press_state(ui.ctx()).press.map(|press| press.origin)
            && rect.contains(p)
            && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
            && !app.dialog_open()
        {
            app.session.set_active(idx);
        }
        let primary = app.session.active_index() == Some(idx);
        if primary {
            app.last_canvas_rect = rect;
            app.last_canvas_layer = ui.layer_id();
        }
        let (view, _) = canvas_view(app, ui, CanvasHost::main(idx), rect, app.ui.views[idx].clone(), primary);
        if !primary {
            app.ui.views[idx] = view;
        }
        shown = Some(id);
    });
    if out.empty_double && app.session.documents().is_empty() && app.jobs.opens.is_empty() {
        let _ = app.open_dialog_file();
    }
    shown.map(|id| (id, out.tabs.map_or(out.document, |tabs| tabs.union(out.document)), out.document))
}

/// The anchor must survive removal of the dragged tab, including when splitting its own group.
fn destination(layout: &Layout<DocId>, dragged: DocId, shown: DocId, side: DockSide) -> Option<DocId> {
    let Node::Tabs { panels, .. } = layout.node_of(&layout.place(&shown)?)? else { return None };
    if side == DockSide::Center && panels.contains(&dragged) {
        return None;
    }
    panels.iter().copied().find(|id| *id != dragged)
}

pub(super) fn drop_document(app: &mut PhotocraftApp, ctx: &egui::Context, dragged: DocId, at: Pos2) {
    if ctx.layer_id_at(at).is_some_and(|layer| layer != app.last_canvas_layer) {
        return;
    }
    let Some((shown, side)) = app.document_panes.iter().find_map(|(id, rect, _)| Some((*id, DockRegion::new(*rect, crate::direction::is_rtl()).side(at)?)))
    else {
        return;
    };
    let Some(anchor) = destination(&app.ui.document_layout, dragged, shown, side) else { return };
    let placement = if side == DockSide::Center { DockPlacement::tab(None) } else { DockPlacement::Split(side) };
    move_tab(app, ctx, dragged, anchor, placement);
}

pub(super) fn move_tab(app: &mut PhotocraftApp, ctx: &egui::Context, id: DocId, anchor: DocId, placement: DockPlacement<DocId>) {
    let join = matches!(placement, DockPlacement::Tab { .. });
    if app.ui.document_layout.apply(Action::move_beside(id, anchor, placement)).is_err() {
        return;
    }
    let Some(from) = document_index(app, id) else { return };
    app.session.set_active(from);
    app.ui.document_windows.arrangement = None;
    super::document_windows::record_groups(app);
    // Window menu order and keyboard cycling follow the tab insertion, including a drop in a pane's center.
    if join
        && let Some(group) = app.ui.document_windows.docked.iter().find(|g| g.documents.contains(&id))
        && let Some(i) = group.documents.iter().position(|doc| *doc == id)
    {
        let slot = group
            .documents
            .get(i + 1)
            .and_then(|doc| document_index(app, *doc))
            .or_else(|| i.checked_sub(1).and_then(|prev| document_index(app, group.documents[prev])).map(|idx| idx + 1));
        if let Some(slot) = slot {
            let to = slot - usize::from(slot > from);
            if from != to {
                let _ = app.run("document.move", serde_json::json!({"document": from, "to": to}));
            }
        }
    }
    ctx.request_repaint();
}

pub(crate) fn drag_guide(app: &PhotocraftApp, ctx: &egui::Context) {
    let Some(payload) = drag::active::<ListDrag<DocTab>>(ctx) else { return };
    let DocTab::Doc(id) = payload.grabbed else { return };
    let Some(at) = pointer::frame(ctx).pos else { return };
    if ctx.layer_id_at(at).is_some_and(|layer| layer != app.last_canvas_layer) {
        return;
    }
    for &(shown, rect, canvas) in &app.document_panes {
        if !canvas.contains(at) {
            continue;
        }
        let region = DockRegion::new(rect, crate::direction::is_rtl());
        if let Some(side) = region.side(at) {
            let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("document dock regions"));
            region.paint(ctx, layer, Some(side), |side| destination(&app.ui.document_layout, id, shown, side).is_some());
        }
    }
}
