use super::{PhotocraftApp, Tool, json};
use craft::behavior::Proposal;
use craft::behavior::overlay::Side;
use craft::color_ui::ui::{PairWell, SwatchPair, Well};
use craft::ui::contract::{Bind, MemoProps, MemoView, Props as _, Show as _, ShowContainer as _, Sizing, Tracked, clicked};
use craft::ui::docking::DockSizes;
use craft::ui::layout::RowAlign;
use craft::ui::layout_components::Row;
use craft::ui::rails::{
    DrawerGroup, LastUsed, ToolRail, ToolSlot, ToolbarDrawer, ToolbarEdit, apply_toolbar_edit, visible_slots,
};
use craft::ui::runtime::env::Label;
use photocraft_engine::prefs::ToolbarCustomization;

use super::tool_commands;

#[cfg(test)]
#[path = "toolbar_docking_tests.rs"]
mod toolbar_docking_tests;
#[cfg(test)]
#[path = "toolbar_flyout_mark_tests.rs"]
mod toolbar_flyout_mark_tests;
#[cfg(test)]
#[path = "toolbar_tab_reveal_tests.rs"]
mod toolbar_tab_reveal_tests;

#[cfg(test)]
#[path = "toolbar_measure_tests.rs"]
mod toolbar_measure_tests;

// ----------------------------------------------------------------------------- toolbar

/// Tool groups separated by hairlines, Photoshop order.
/// Photoshop toolbar: divider-separated sections of slots; each slot is a flyout group whose button
/// shows the group's last-used tool.
pub(crate) const TOOL_SECTIONS: &[&[&[Tool]]] = &[
    &[&[Tool::Move]],
    &[&[Tool::RectMarquee, Tool::EllipseMarquee, Tool::Lasso, Tool::PolygonLasso],
      &[Tool::MagicWand], &[Tool::Crop], &[Tool::Eyedropper]],
    &[&[Tool::Brush, Tool::Pencil], &[Tool::CloneStamp], &[Tool::Eraser],
      &[Tool::Gradient, Tool::PaintBucket], &[Tool::Smudge, Tool::Dodge, Tool::Burn]],
    &[&[Tool::Type], &[Tool::Rectangle, Tool::EllipseShape, Tool::Line]],
    &[&[Tool::Hand], &[Tool::Zoom]],
];

/// Position of `tool` in [`TOOL_SECTIONS`] read top to bottom, slot by slot. Tools outside the
/// toolbar sort last. A key's first tool and the Edit Toolbar drawer's list follow this order.
pub(crate) fn toolbar_position(tool: Tool) -> usize {
    TOOL_SECTIONS.iter().flat_map(|section| section.iter()).flat_map(|slot| slot.iter()).position(|&t| t == tool).unwrap_or(usize::MAX)
}

/// Opens the Edit Toolbar drawer beside the rail. The rail's "…" button and the `edit.toolbar` command both come here.
pub(crate) fn open_drawer(app: &mut PhotocraftApp) {
    app.ui.toolbar_drawer = true;
}

/// The toolbar's group layout from Edit › Toolbar (`edit.toolbar`), as tools: the slots' groups
/// in order, then the Extra Tools groups. Names were resolved by the engine
/// (`ToolbarCustomization::layout`), which writes `Tool` debug names.
pub(crate) fn tool_layout(_custom: &ToolbarCustomization) -> (Vec<Vec<Tool>>, Vec<Vec<Tool>>) {
    (TOOL_SECTIONS.iter().flat_map(|section| section.iter().map(|slot| slot.to_vec())).collect(), Vec::new())
}

/// Every tool in layout order: the slots' groups, then the extras. Shift+letter steps through a
/// key's tools in this order, across slots.
pub(crate) fn layout_order(custom: &ToolbarCustomization) -> Vec<Tool> {
    let (toolbar, extras) = tool_layout(custom);
    toolbar.into_iter().chain(extras).flatten().collect()
}

/// The default slot (section, index in [`TOOL_SECTIONS`] read slot by slot) that holds `tool`.
fn home_slot(tool: Tool) -> Option<(usize, usize)> {
    let mut index = 0usize;
    for (si, section) in TOOL_SECTIONS.iter().enumerate() {
        for slot in section.iter() {
            if slot.contains(&tool) {
                return Some((si, index));
            }
            index += 1;
        }
    }
    None
}

/// The slots the toolbar draws: one per toolbar group of the stored layout, in order, each
/// listing its group's tools in order. Consecutive groups whose first tools come from the same
/// default section share a section, so the default layout keeps its dividers. Each slot carries
/// the index of its first tool's default slot in `TOOL_SECTIONS` (or one past the defaults when
/// that index is taken), so its flyout stays put when other slots are hidden or moved.
pub(crate) fn layout_sections(custom: &ToolbarCustomization) -> Vec<Vec<(usize, Vec<Tool>)>> {
    let (groups, _) = tool_layout(custom);
    let defaults: usize = TOOL_SECTIONS.iter().map(|section| section.len()).sum();
    let mut used: Vec<usize> = Vec::new();
    let mut sections: Vec<Vec<(usize, Vec<Tool>)>> = Vec::new();
    let mut last_section = None;
    for (i, group) in groups.into_iter().enumerate() {
        let home = group.first().copied().and_then(home_slot);
        let index = match home {
            Some((_, slot)) if !used.contains(&slot) => slot,
            _ => defaults + i,
        };
        used.push(index);
        let section = home.map(|(si, _)| si);
        if sections.is_empty() || section != last_section {
            sections.push(Vec::new());
        }
        last_section = section;
        if let Some(current) = sections.last_mut() {
            current.push((index, group));
        }
    }
    sections
}

/// The tool each slot shows when the current tool is not in it: the most recent tool of `group_tools` (most recent first)
/// that the slot holds.
fn last_used(slots: &[ToolSlot<Tool>], group_tools: &[Tool]) -> LastUsed<Tool> {
    let mut last = LastUsed::default();
    for slot in slots {
        if let Some(tool) = group_tools.iter().find(|tool| slot.tools.iter().any(|held| held.id == **tool)) {
            last.set(slot.id, *tool);
        }
    }
    last
}

/// The cells of the toolbar's grid: its visible slots and the Edit Toolbar button. The dock column's width in steps goes
/// up to this many content columns.
pub(crate) fn cells(app: &PhotocraftApp) -> usize {
    visible_slots(&app.toolbar_slots.get(&app.session.prefs), &[]).len() + 1
}

/// The side of the toolbar its tool flyouts, "…" flyout and Edit Toolbar drawer open on: the end (the right in a
/// left-to-right layout) wherever the toolbar is docked or floats, as in the reference application, which opens them
/// to the right even when the toolbar sits on the right between the dock's columns. The overlay flips them to the
/// other side only when they would leave the window.
const FLYOUTS_OPEN: Side = Side::End;

/// The rail over `slots`, its flyouts and drawer opening on `opens`.
fn rail<'a>(
    slots: &'a Tracked<Vec<ToolSlot<Tool>>>,
    current: &'a Tool,
    remembered: &'a Tracked<LastUsed<Tool>>,
    opens: Side,
    editing: bool,
) -> ToolRail<'a, Tool> {
    let rail = ToolRail::new(Label::Empty, slots, current, remembered).opens(opens);
    // The drawer's open flag is the one source of "editing".
    if editing { rail.editing() } else { rail }
}

/// The toolbar footer redraws when the colour swatches change.
#[derive(MemoProps)]
struct FooterProps<'a> {
    version: u64,
    #[memo_props(covered_by = "version", reason = "the footer's version holds everything the footer shows of the app")]
    app: &'a mut PhotocraftApp,
}

fn footer(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let props = FooterProps { version: super::region_versions::toolbar_footer(app), app };
    let _ = MemoView::new("photocraft.toolbar_footer", props, |props: &mut FooterProps<'_>, ui: &mut egui::Ui| color_chips(props.app, ui)).show(ui);
}

/// What the rail's measured height depends on: the width and room it is laid out in, the slots (the same `Arc` while
/// the preferences are the same), where its flyouts open, the Edit Toolbar drawer, and the scale, direction and resolved
/// tokens (theme, density, text size) it is drawn with. The current and remembered tools change which icon a button
/// shows, not its size, and the footer's buttons keep their sizes whatever they show.
#[derive(Clone)]
struct MeasureKey {
    width: u32,
    room: [u32; 2],
    slots: super::tool_commands::RailSlots,
    opens: Side,
    editing: bool,
    pixels_per_point: u32,
    rtl: bool,
    tokens: std::sync::Arc<craft::ui::style::UiTokens>,
}

impl PartialEq for MeasureKey {
    fn eq(&self, other: &Self) -> bool {
        (self.width, self.room, self.opens, self.editing, self.pixels_per_point, self.rtl)
            == (other.width, other.room, other.opens, other.editing, other.pixels_per_point, other.rtl)
            && std::sync::Arc::ptr_eq(&self.slots, &other.slots)
            && std::sync::Arc::ptr_eq(&self.tokens, &other.tokens)
    }
}

/// The height of the toolbar's rail laid out `width` wide: as many tool columns as `width` holds, with the footer.
///
/// The dock asks for it on every frame before it shows the rail, and a measuring run of the rail (every tool button
/// and the footer, each resolving its command) was the largest part of the UI pass (#15493). The last height is kept
/// with what it depends on ([`MeasureKey`]) and measured again only when one of them changes.
pub(crate) fn measure(app: &mut PhotocraftApp, ui: &egui::Ui, width: f32) -> f32 {
    thread_local! {
        static LAST: std::cell::RefCell<Option<(MeasureKey, f32)>> = const { std::cell::RefCell::new(None) };
    }
    let slots = app.toolbar_slots.get(&app.session.prefs);
    let (opens, editing) = (FLYOUTS_OPEN, app.ui.toolbar_drawer);
    let env = craft::ui::runtime::env::Env::of(ui);
    let room = ui.available_size();
    let key = MeasureKey {
        width: width.to_bits(),
        room: [room.x.to_bits(), room.y.to_bits()],
        slots: std::sync::Arc::clone(&slots),
        opens,
        editing,
        pixels_per_point: ui.ctx().pixels_per_point().to_bits(),
        rtl: env.direction.is_rtl(),
        tokens: std::sync::Arc::clone(&env.tokens),
    };
    if let Some(height) = LAST.with(|last| last.borrow().as_ref().filter(|(kept, _)| *kept == key).map(|(_, height)| *height)) {
        return height;
    }
    let height = measure_now(app, ui, width);
    LAST.with(|last| *last.borrow_mut() = Some((key, height)));
    height
}

/// [`measure`] without the kept height: a measuring run of the rail.
fn measure_now(app: &mut PhotocraftApp, ui: &egui::Ui, width: f32) -> f32 {
    let slots = app.toolbar_slots.get(&app.session.prefs);
    let remembered = app.toolbar_slots.remembered(last_used(&slots, &app.ui.group_tools));
    let current = app.ui.tool;
    let (opens, editing) = (FLYOUTS_OPEN, app.ui.toolbar_drawer);
    rail(&slots, &current, &remembered, opens, editing).measure_rail(ui, width, |ui, _| footer(app, ui)).y
}

pub(crate) const MAX_COLUMNS: u16 = 3;

const SIDEBAR: &str = "pixelplacer.tools";

pub(crate) fn saved_columns(ctx: &egui::Context) -> Option<u16> {
    ctx.data_mut(|data| data.get_persisted::<u16>(egui::Id::unique(SIDEBAR)))
}

pub(crate) fn set_columns(ctx: &egui::Context, columns: u16) {
    ctx.data_mut(|data| {
        data.insert_persisted(egui::Id::unique(SIDEBAR), columns.clamp(1, MAX_COLUMNS))
    });
    ctx.request_repaint();
}

/// The fixed left toolbar uses whole tool columns. The narrowest stop also fits the full color pair.
pub(crate) fn sidebar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let sizes = DockSizes::of_scope(ui);
    let padding = craft::ui::runtime::env::Env::of(ui)
        .tokens
        .space
        .pad
        .control;
    let mut active = Well::Primary;
    let chips = chip_pair(app, &mut active)
        .measure_in(ui, Proposal::Ideal)
        .x;
    let width = |columns: u16| {
        (sizes.rail_first + f32::from(columns - 1) * sizes.rail_step).max(chips + 2.0 * padding)
    };
    let nearest = |x: f32| {
        (1..=MAX_COLUMNS)
            .min_by(|&a, &b| (width(a) - x).abs().total_cmp(&(width(b) - x).abs()))
            .unwrap_or(1)
    };

    let columns = saved_columns(ui.ctx())
        .unwrap_or_else(|| {
            let previous = egui::PanelState::load(ui.ctx(), ui.make_persistent_id(SIDEBAR));
            let columns = previous.map_or(1, |state| nearest(state.size().x));
            set_columns(ui.ctx(), columns);
            columns
        })
        .clamp(1, MAX_COLUMNS);
    let room = ui.available_rect_before_wrap();
    let edge = room.left() + width(columns);
    egui::Panel::left(SIDEBAR)
        .exact_size(width(columns))
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(ui.visuals().panel_fill))
        .show(ui, |ui| toolbar(app, ui));
    let grip = ui.style().interaction.resize_grab_radius_side;
    let hit = egui::Rect::from_x_y_ranges(edge - grip..=edge + grip, room.y_range());
    let response = ui
        .interact(
            hit,
            ui.make_persistent_id("tool-column-resize"),
            egui::Sense::drag(),
        )
        .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
    let stepped = resize_columns(ui, &response, columns);
    let next = if (response.dragged() || response.drag_stopped())
        && let Some(pos) = response.interact_pointer_pos()
    {
        nearest(pos.x - room.left())
    } else {
        stepped
    };
    if next != columns {
        set_columns(ui.ctx(), next);
    }

    let stroke = if response.dragged() || response.hovered() || response.has_focus() {
        ui.style().interact(&response).fg_stroke
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke
    };
    ui.painter()
        .vline(edge - 0.5 * stroke.width, room.y_range(), stroke);
}

/// Keyboard and assistive technology resize the toolbar one column at a time.
fn resize_columns(ui: &egui::Ui, grip: &egui::Response, columns: u16) -> u16 {
    use egui::accesskit::{Action, ActionData, Orientation, Role};
    grip.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(Role::Splitter, ui.is_enabled(), "Resize toolbar");
        info.value = Some(f64::from(columns));
        info
    });
    ui.ctx().accesskit_node_builder(grip.id, |node| {
        node.set_orientation(Orientation::Vertical);
        node.set_min_numeric_value(1.0);
        node.set_max_numeric_value(f64::from(MAX_COLUMNS));
        node.set_numeric_value_step(1.0);
        node.add_action(Action::SetValue);
        if columns > 1 {
            node.add_action(Action::Decrement);
        }
        if columns < MAX_COLUMNS {
            node.add_action(Action::Increment);
        }
    });
    let focused = grip.has_focus();
    ui.input_mut(|input| {
        let mut next = columns;
        for request in input.accesskit_action_requests(grip.id, Action::SetValue) {
            if let Some(ActionData::NumericValue(value)) = request.data {
                next = value.round() as u16;
            }
        }
        let right = input.num_accesskit_action_requests(grip.id, Action::Increment) > 0
            || (focused && input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight));
        let left = input.num_accesskit_action_requests(grip.id, Action::Decrement) > 0
            || (focused && input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft));
        next.saturating_add(u16::from(right))
            .saturating_sub(u16::from(left))
            .clamp(1, MAX_COLUMNS)
    })
}

/// The tool palette: a `ToolRail` over the slots, with the colour chips in its footer, and, while the Edit Toolbar drawer is open, the drawer beside it. The Toolbar panel's group view
/// shows it in the group's full rect; the rail takes as many tool columns as the rect's width holds.
///
/// A frame can run this twice. Every outcome comes from the pass's own widgets (a click, a drop), and the slots and
/// remembered tools are read again at the start of each pass, so a second pass applies only its own input.
pub fn toolbar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let slots = app.toolbar_slots.get(&app.session.prefs);
    let remembered = app.toolbar_slots.remembered(last_used(&slots, &app.ui.group_tools));
    let current = app.ui.tool;
    let (opens, editing) = (FLYOUTS_OPEN, app.ui.toolbar_drawer);
    let out = rail(&slots, &current, &remembered, opens, editing)
        .sizing(Sizing::Fill).footer_scrolls().show_rail(ui, |ui, _| footer(app, ui));

    if let Some(tool) = out.select {
        crate::tool_memory::select(app, tool);
    }
    // A double click on Hand fits the image on screen, on Zoom shows it at 100% (Photoshop); with no document open there
    // is nothing to do. The framework reports no double click after a modified click.
    match out.double_clicked {
        Some(Tool::Hand) => {
            let _ = crate::menus::invoke(app, &ctx, "view.fitOnScreen", json!({}));
        }
        Some(Tool::Zoom) => {
            let _ = crate::menus::invoke(app, &ctx, "view.actualPixels", json!({}));
        }
        _ => {}
    }
    if let Some(next) = &out.last_used {
        for slot in slots.iter() {
            if let Some(tool) = next.get(slot.id)
                && remembered.get(slot.id) != Some(tool)
            {
                app.ui.remember_group_tool(*tool);
            }
        }
    }
    if out.edit_toolbar.as_ref().is_some_and(clicked) {
        open_drawer(app);
    }
    if app.ui.toolbar_drawer {
        show_drawer(app, ui, &ctx, &slots, opens, &out);
    }
}

/// The Edit Toolbar drawer beside the rail: its tool list, and the arrangement edits saved through `edit.toolbar`.
fn show_drawer(
    app: &mut PhotocraftApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    slots: &[ToolSlot<Tool>],
    opens: Side,
    rail: &craft::ui::rails::ToolRailOutput<Tool>,
) {
    // Every tool is listed in toolbar order; the drawer dims the ones the toolbar holds.
    let all = layout_order(&app.session.prefs().toolbar);
    let groups = [DrawerGroup::new(tl!("All Tools").to_string(), all.into_iter().map(tool_commands::rail_tool).collect())];
    let mut drawer = ToolbarDrawer::new(rail.response.rect, &groups, slots, rail.dropped).opens(opens);
    if let Some(opener) = &rail.edit_toolbar {
        drawer = drawer.opened_by(opener);
    }
    let out = drawer.show(ui);
    if let Some(tool) = out.select {
        crate::tool_memory::select(app, tool);
    }
    if !out.edits.is_empty() {
        // `DropAt::NewSlot { before }` counts the slots as the rail was given them, the same list the edits apply to.
        let defaults = tool_commands::slots(&ToolbarCustomization::default());
        let mut arranged = slots.to_vec();
        for edit in &out.edits {
            arranged = apply_toolbar_edit(&arranged, edit, &defaults);
        }
        let params = if matches!(out.edits.last(), Some(ToolbarEdit::Reset)) {
            json!({"reset": true})
        } else {
            json!({"toolbar": tool_commands::saved_groups(&arranged)})
        };
        if let Err(e) = crate::menus::invoke(app, ctx, "edit.toolbar", params) {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
    if out.closed {
        app.ui.toolbar_drawer = false;
    }
}

/// Photoshop's foreground / background colour chips: `SwatchPair` in host-picker mode, the
/// foreground in front, Default Colors (D) and Switch Colors (X) over them, centred in the tool
/// column.
fn chip_pair<'a>(app: &PhotocraftApp, active: &'a mut Well) -> SwatchPair<'a> {
    let tools = &app.session.tools;
    let wells = [
        PairWell::new(tl!("Set foreground color"), crate::panels::color::srgba(tools.foreground)),
        PairWell::new(tl!("Set background color"), crate::panels::color::srgba(tools.background)),
    ];
    SwatchPair::new(tl!("Colors"), wells, Bind::bound(active))
        .popover(false)
        .click_activates(false)
        .default_button(tl!("Default Foreground and Background Colors (D)"))
        .swap_button(tl!("Switch Foreground and Background Colors (X)"))
}

/// The colour chips: a click on a chip opens the Color Picker for that colour (Photoshop).
pub(super) fn color_chips(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let mut active = Well::Primary;
    let Some(out) = Row::new().fill_width().align(RowAlign::Center).show(ui, |ui, _| chip_pair(app, &mut active).show(ui)).inner else { return };
    match out.clicked {
        Some(Well::Secondary) => {
            crate::color_picker_ui::open(app, "background");
        }
        Some(_) => {
            crate::color_picker_ui::open(app, "foreground");
        }
        None => {}
    }
    if out.swap {
        chip_command(app, "tools.swapColors");
    }
    if out.defaults {
        chip_command(app, "tools.defaultColors");
    }
}

/// Run Switch Colors or Default Colors from the chips. As in Photoshop, characters highlighted
/// in the type layer being edited take the new foreground colour, like picking one (#5690).
fn chip_command(app: &mut PhotocraftApp, id: &str) {
    if app.run(id, json!({})).is_ok() {
        crate::type_tool::foreground_changed(app);
    }
}
