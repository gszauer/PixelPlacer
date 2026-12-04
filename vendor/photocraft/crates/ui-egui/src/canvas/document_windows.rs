//! Synchronizes document tab groups with the session, including layouts saved before documents stayed docked.
use craft::behavior::Axis;
use craft::behavior::dock::{Action, Arrangement, DockPlacement, Layout, Node, SplitSize};
use photocraft_doc::DocId;

use crate::PhotocraftApp;

pub(crate) fn sync_documents(app: &mut PhotocraftApp, ids: &[DocId]) {
    let active = app.session.active().map(|s| s.doc.id);
    let windows = &mut app.ui.document_windows;
    if !windows.floating.is_empty() {
        windows.consolidate(active.as_ref());
        app.ui.window_views.clear();
    }
    if app.ui.document_layout.root.is_none() && !windows.docked.is_empty() {
        restore_groups(app);
    }
    let layout = &mut app.ui.document_layout;
    let held: Vec<_> = layout.panels().into_iter().copied().collect();
    for id in held.iter().filter(|id| !ids.contains(id)) {
        let _ = layout.apply(Action::close(*id));
    }
    let mut anchor = app.document_focus.filter(|id| layout.contains(id)).or_else(|| layout.panels().first().map(|p| **p));
    for &id in ids.iter().filter(|id| !held.contains(id)) {
        let action = match anchor {
            Some(other) => Action::open_at(id, other, DockPlacement::tab(None)),
            None => Action::open(id, None),
        };
        if layout.apply(action).is_ok() {
            anchor = Some(id);
        }
    }
    // File drops, background opens and document.move can insert at a specific session index.
    let order_changed = !app.view_docs.is_empty() && app.view_docs != ids;
    if order_changed && let Some(root) = &mut layout.root {
        fn order(node: &mut Node<DocId>, ids: &[DocId]) {
            match node {
                Node::Tabs { panels, active, .. } => {
                    let shown = panels.get(*active).copied();
                    panels.sort_by_key(|doc| ids.iter().position(|id| id == doc));
                    *active = shown.and_then(|doc| panels.iter().position(|id| *id == doc)).unwrap_or(0);
                }
                Node::Split { first, second, .. } => {
                    order(first, ids);
                    order(second, ids);
                }
                _ => {}
            }
        }
        order(root, ids);
    }
    let changed = active.is_some_and(
        |id| !matches!(layout.place(&id).and_then(|p| layout.node_of(&p)), Some(Node::Tabs { panels, active, .. }) if panels.get(*active) == Some(&id)),
    );
    if changed && let Some(id) = active {
        let _ = layout.apply(Action::activate(id));
    }
    if order_changed || changed || held.len() != ids.len() || held.iter().any(|id| !ids.contains(id)) {
        record_groups(app);
    }
    app.document_focus = active;
}

/// Keep the flat group list used by the arrangement commands in the same order as the pane tree.
pub(super) fn record_groups(app: &mut PhotocraftApp) {
    use craft::behavior::dock::DocumentGroup;
    fn visit(node: &Node<DocId>, groups: &mut Vec<DocumentGroup<DocId>>) {
        match node {
            Node::Tabs { panels, active, .. } => {
                let mut group = DocumentGroup::new(groups.len() as u64, panels.clone());
                group.shown = panels.get(*active).copied();
                groups.push(group);
            }
            Node::Split { first, second, .. } => {
                visit(first, groups);
                visit(second, groups);
            }
            _ => {}
        }
    }
    let groups = &mut app.ui.document_windows.docked;
    groups.clear();
    if let Some(root) = &app.ui.document_layout.root {
        visit(root, groups);
    }
}

/// Convert a legacy tiled layout (or the consolidate command) into the same resizable panes as a drop.
pub(super) fn restore_groups(app: &mut PhotocraftApp) {
    let windows = &app.ui.document_windows;
    let cells: Vec<_> = windows
        .docked
        .iter()
        .filter(|g| !g.documents.is_empty())
        .map(|g| {
            let selected = g.shown.and_then(|id| g.documents.iter().position(|d| *d == id)).unwrap_or(0);
            Node::tabs(g.documents.clone(), selected)
        })
        .collect();
    fn row(mut cells: Vec<Node<DocId>>, axis: Axis) -> Option<Node<DocId>> {
        let n = cells.len();
        if n < 2 {
            return cells.pop();
        }
        let len = n / 2;
        let rest = cells.split_off(len);
        Some(Node::split(axis, SplitSize::Ratio(len as f32 / n as f32), row(cells, axis)?, row(rest, axis)?))
    }
    use Arrangement::*;
    let n = cells.len();
    let columns = match windows.arrangement {
        Some(TwoUpHorizontal | ThreeUpHorizontal | TileAllHorizontally) => 1,
        Some(FourUp) => 2,
        Some(SixUp) => 3,
        Some(Tile) => (n as f32).sqrt().ceil() as usize,
        _ => n,
    }
    .max(1);
    let root = if windows.arrangement == Some(ThreeUpStacked) && n > 1 {
        let mut cells = cells.into_iter();
        cells.next().zip(row(cells.collect(), Axis::Y)).map(|(a, b)| Node::split(Axis::X, SplitSize::Ratio(0.5), a, b))
    } else {
        row(cells.chunks(columns).filter_map(|group| row(group.to_vec(), Axis::X)).collect(), Axis::Y)
    };
    app.ui.document_layout = Layout::new(root, Vec::new());
}
