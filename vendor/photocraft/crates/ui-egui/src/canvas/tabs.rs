//! The main window's document tab strip: one framework `DocumentTabs` over the docked documents and the files still
//! opening, the tab menu, and the title a document's tab and canvas show.

use craft::ui::contract::overlay::Anchor;
use craft::ui::contract::{Bind, BodyCx, Entry, Remember as _, Trigger};
use craft::ui::menu::Menu;
use craft::ui::tabs::{DocumentTab, DocumentTabs, DocumentTabsEvent, DocumentTabsOutput};
use egui::{Pos2, Response};
use photocraft_doc::DocId;
use photocraft_engine::jobs::JobId;

use super::{PhotocraftApp, fmt_zoom, mode_label};
use crate::file_open::DropTo;
use serde_json::json;

/// A tab of the document strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum DocTab {
    /// An open document.
    Doc(DocId),
    /// A file still opening in the background (#210): its job.
    Opening(JobId),
}

/// The tab menu while it is open: the document it was asked for and where it hangs. It names the document, not its
/// place on the strip, so a reorder while the menu is open cannot point it at another tab.
#[derive(Clone, Debug, Default)]
struct TabMenu(Option<(DocId, Pos2)>);

/// The index of document `id` in the session's document list.
pub(crate) fn document_index(app: &PhotocraftApp, id: DocId) -> Option<usize> {
    app.session.documents().iter().position(|st| st.doc.id == id)
}

/// The body of the canvas panel's tabs region: the strip, what the user did on it, and the tab menu a right click
/// asked for.
pub(super) fn strip(app: &mut PhotocraftApp, ui: &mut egui::Ui, cx: &mut BodyCx<'_>, ids: &[DocId], selected: Option<DocId>, focused: bool) {
    let ctx = ui.ctx().clone();
    let out = tabs(app, ui, ids, selected, focused);
    let response = out.response.clone();
    if let Some(menu) = apply(app, &ctx, out, ids, selected) {
        cx.keep::<TabMenu>().0 = Some(menu);
    }
    tab_menu(app, ui, cx, &response);
}

/// The tab strip: a tab per docked document, in document order, then one per file still opening. The tab of the
/// active document is selected when it is docked, or the opening file whose progress is shown.
fn tabs(app: &PhotocraftApp, ui: &mut egui::Ui, ids: &[DocId], selected: Option<DocId>, focused: bool) -> DocumentTabsOutput<DocTab> {
    let docs = app.session.documents();
    let mut tabs: Vec<DocumentTab<DocTab>> = ids
        .iter()
        .filter_map(|id| document_index(app, *id))
        .filter_map(|i| {
            let st = docs.get(i)?;
            let zoom = app.ui.views.get(i).map_or(100.0, |v| v.zoom * 100.0);
            Some(DocumentTab::new(DocTab::Doc(st.doc.id), tab_title_at(app, i, zoom)).modified(st.is_dirty()))
        })
        .collect();
    if focused {
        tabs.extend(
            crate::jobs_ui::open_tabs(app)
                .into_iter()
                .map(|(job, name, fraction)| DocumentTab::new(DocTab::Opening(job), name).progress(fraction).movable(false).close_label(tl!("Cancel opening"))),
        );
    }
    let selected = app.jobs.focus.filter(|_| focused).map(DocTab::Opening).or_else(|| selected.map(DocTab::Doc));
    let mut strip =
        DocumentTabs::new(tl!("Documents"), &tabs).reorderable(true).tear_off(true).large(app.session.prefs().workspace.large_tabs).takes_files(true);
    if let Some(tab) = selected {
        strip = strip.selected(tab);
    }
    strip.show(ui)
}

/// Applies what the user did on the strip this pass. The strip reports only the input its own pass received, so a
/// second pass of a frame applies nothing twice. Returns the tab menu a right click asked for.
fn apply(app: &mut PhotocraftApp, ctx: &egui::Context, out: DocumentTabsOutput<DocTab>, ids: &[DocId], selected: Option<DocId>) -> Option<(DocId, Pos2)> {
    let mut menu = None;
    // A Move-tool drag over a tab turns into a layer transfer to that document (`layer_transfer`).
    if let Some(DocTab::Doc(id)) = out.hovered
        && crate::layer_transfer::pointer_if_armed(app, ctx).is_some()
        && let Some(i) = document_index(app, id)
    {
        crate::layer_transfer::over_tab(app, ctx, i);
    }
    for event in out.events {
        match event {
            DocumentTabsEvent::EmptyDoubleClick => {
                if let Some(id) = selected {
                    show_tab(app, DocTab::Doc(id));
                }
                run(app, ctx, "file.new", json!({}));
            }
            DocumentTabsEvent::Selected(tab) | DocumentTabsEvent::Picked(tab) | DocumentTabsEvent::Activated(tab) => show_tab(app, tab),
            DocumentTabsEvent::CloseRequested(DocTab::Doc(id)) => close_document(app, ctx, id),
            DocumentTabsEvent::CloseRequested(DocTab::Opening(job)) => {
                let _ = crate::jobs_ui::cancel(app, job);
            }
            DocumentTabsEvent::Reordered { documents, before, .. } | DocumentTabsEvent::DroppedInto { documents, over: before, .. } => {
                let before = match before {
                    Some(DocTab::Doc(id)) => Some(id),
                    _ => None,
                };
                for tab in documents {
                    if let DocTab::Doc(id) = tab
                        && let Some(&anchor) = ids.iter().find(|&&other| other != id)
                    {
                        if before == Some(id) {
                            continue;
                        }
                        super::document_area::move_tab(app, ctx, id, anchor, craft::behavior::dock::DockPlacement::tab(before));
                    }
                }
            }
            DocumentTabsEvent::TornOff { documents, at, .. } => {
                for tab in documents {
                    if let DocTab::Doc(id) = tab {
                        super::document_area::drop_document(app, ctx, id, at);
                    }
                }
            }
            DocumentTabsEvent::FilesDropped { files, before, .. } => {
                // The files open before the tab they were dropped in front of, or after every document.
                let slot = match before {
                    Some(DocTab::Doc(id)) => document_index(app, id),
                    _ => None,
                }
                .unwrap_or(app.session.documents().len());
                if let Some(id) = selected {
                    show_tab(app, DocTab::Doc(id));
                    app.document_focus = Some(id);
                }
                app.open_dropped(ctx, files, DropTo::Slot(slot));
            }
            DocumentTabsEvent::ContextMenu(request) => {
                if let DocTab::Doc(id) = request.key {
                    menu = Some((id, request.at));
                }
            }
            _ => {}
        }
    }
    menu
}

/// The guarded close shared by the tab strip and a tiled document's title.
pub(super) fn close_document(app: &mut PhotocraftApp, ctx: &egui::Context, id: DocId) {
    if let Some(index) = document_index(app, id) {
        let _ = crate::menus::invoke(app, ctx, "file.close", json!({"document": index}));
    }
}

/// A chosen tab: a document tab shows that document, an opening tab its progress.
fn show_tab(app: &mut PhotocraftApp, tab: DocTab) {
    match tab {
        DocTab::Doc(id) => {
            if let Some(i) = document_index(app, id) {
                app.session.set_active(i);
                app.jobs.focus = None;
            }
        }
        DocTab::Opening(job) => app.jobs.focus = Some(job),
    }
}

/// Runs a tab command through the menus' guarded path; a refusal goes to the status line.
fn run(app: &mut PhotocraftApp, ctx: &egui::Context, id: &'static str, params: serde_json::Value) {
    if let Err(e) = crate::menus::invoke(app, ctx, id, params) {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

/// The tab menu for the document a right click (or the menu key) named, at the place the request gave. It closes
/// when an entry runs, when it is dismissed and when its document is gone.
fn tab_menu(app: &mut PhotocraftApp, ui: &mut egui::Ui, cx: &mut BodyCx<'_>, strip: &Response) {
    let Some((id, at)) = cx.keep::<TabMenu>().0 else { return };
    let Some(index) = document_index(app, id) else {
        cx.keep::<TabMenu>().0 = None;
        return;
    };
    let count = app.session.documents().len();
    let has_path = app.session.documents()[index].path.is_some();
    let items = tab_context_items(index, count, has_path);
    let mut entries = Vec::with_capacity(items.len() + 1);
    for (row, (label, command, _, enabled)) in items.iter().enumerate() {
        entries.push(Entry::new(row, tl!(*label)).enabled(*enabled));
        if *command == "file.closeOthers" {
            entries.push(Entry::separator());
        }
    }
    let mut open = true;
    let picked =
        Menu::new(tl!("Document Tab")).opened_by(strip, Trigger::Manual).anchor(Anchor::Point(at)).open(Bind::bound(&mut open)).pick(ui, &entries).picked;
    if !open || picked.is_some() {
        cx.keep::<TabMenu>().0 = None;
    }
    if let Some((_, command, params, _)) = picked.and_then(|row| items.into_iter().nth(row)) {
        if command == "window.arrange.consolidateAllToTabs" {
            app.session.set_active(index);
        }
        run(app, ui.ctx(), command, params);
    }
}

pub(crate) type TabMenuItem = (&'static str, &'static str, serde_json::Value, bool);

/// File actions use the clicked document's session index, even when another tab is active.
pub(crate) fn tab_context_items(index: usize, count: usize, has_path: bool) -> [TabMenuItem; 5] {
    [
        ("Consolidate All to Here", "window.arrange.consolidateAllToTabs", json!({}), count > 1),
        ("Close", "file.close", json!({"document": index}), true),
        ("Close All", "file.closeAll", json!({}), true),
        ("Close Others", "file.closeOthers", json!({"document": index}), count > 1),
        (crate::menus::reveal_label(), "file.revealInFinder", json!({"document": index}), has_path),
    ]
}

/// Photoshop's tab title: "name @ 50% (Layer 1, RGB/8)" at `zoom` percent, with "(Layer 1, Layer Mask/8)" when the
/// mask is targeted, "(Layer 1, Quick Mask/8)" in Quick Mask mode and "(Layer 1, Red/8)" or "(Layer 1, Alpha 1/8)"
/// when a single colour or alpha channel is; the Background layer's name is omitted. The tab's modified mark shows
/// unsaved changes, so the text carries none.
pub(crate) fn tab_title_at(app: &PhotocraftApp, i: usize, zoom: f32) -> String {
    use photocraft_engine::channel_cmds::{self, ChannelTarget};
    let Some(st) = app.session.documents().get(i) else { return String::new() };
    // Quick Mask mode targets the mask, not the layer (see `paint_target`): painting and Free
    // Transform change the red overlay, so the tab names it after the layer, as Photoshop's does.
    let quick_mask = st.doc.quick_mask.is_some() && st.channel_view.target == ChannelTarget::Composite;
    let active_layer = st.active_layer.and_then(|id| st.doc.layer(id)).filter(|l| !st.doc.is_background(l.id));
    let mask = app.session.active_index() == Some(i) && app.ui.mask_target && active_layer.is_some_and(|l| l.mask.is_some());
    // A single channel target names that channel, as Photoshop does (#17711): the Channels panel's
    // colour names ("Red", "Cyan", "Lightness") or the alpha channel's own name. Two colour
    // channels together, and the Background active, are not measured: they keep the mode's name.
    let alone = |k: usize| st.channel_view.selected_colors.iter().all(|&c| c == k);
    let channel = match st.channel_view.target {
        _ if active_layer.is_none() => None,
        ChannelTarget::Alpha(k) => st.doc.channels.get(k).map(|c| c.name.clone()),
        ChannelTarget::Color(k) if alone(k) => channel_cmds::color_names(st.doc.mode).get(k).map(|name| (*name).to_string()),
        _ => None,
    };
    let model = if quick_mask {
        tl!("Quick Mask").to_string()
    } else if mask {
        tl!("Layer Mask").to_string()
    } else if let Some(name) = &channel {
        name.clone()
    } else {
        mode_label(&st.doc).to_string()
    };
    let layer = active_layer.map(|l| format!("{}, ", l.name)).unwrap_or_default();
    // An Indexed or Bitmap document names only its mode, with no bit depth: "(Index)",
    // "(Bitmap)" (#17607). A mask target and every other mode keep "RGB/8" and so on.
    let mode = match (mask || quick_mask, st.doc.mode) {
        (false, photocraft_doc::ColorMode::Indexed) => "Index".to_string(),
        (false, photocraft_doc::ColorMode::Bitmap) => "Bitmap".to_string(),
        _ => format!("{model}/{}", st.doc.depth.bits()),
    };
    // A save in progress: "name @ 100% (Layer 1, RGB/16) - Saving 45%", as Photoshop does (#3389).
    let saving = crate::jobs_ui::save_progress(app, st.doc.id).map(|s| format!(" - {s}")).unwrap_or_default();
    format!("{} @ {}% ({layer}{mode}){saving}", titled_name(app, st), fmt_zoom(zoom))
}

/// The document's name as its tab and window title show it: "© name" when File Info marks it
/// Copyrighted, as Photoshop does (#13821).
pub(crate) fn titled_name(app: &PhotocraftApp, st: &photocraft_engine::DocState) -> String {
    let copyrighted = app.doc_queries.copyrighted(&app.session, st);
    format!("{}{}", if copyrighted { "\u{a9} " } else { "" }, st.doc.name)
}

pub(super) fn main_canvas_document(app: &PhotocraftApp) -> Option<usize> {
    app.session.active_index()
}

#[cfg(test)]
/// Convert a final tab index in the visible (docked-only) strip to the document list index,
/// keeping hidden floating documents in their existing relative order.
pub(super) fn move_target_after_filter(visible: &[usize], from: usize, to: usize, document_count: usize) -> usize {
    let remaining: Vec<usize> = visible.iter().copied().filter(|&doc| doc != from).collect();
    match remaining.get(to) {
        Some(&doc) if doc > from => doc - 1,
        Some(&doc) => doc,
        None => document_count.saturating_sub(1),
    }
}

#[cfg(test)]
#[path = "../file_info_copyright_title_tests.rs"]
mod file_info_copyright_title_tests;

#[cfg(test)]
#[path = "tab_indexed_bitmap_label_tests.rs"]
mod tab_indexed_bitmap_label_tests;

#[cfg(test)]
#[path = "../tab_title_channel_target_tests.rs"]
mod tab_title_channel_target_tests;
