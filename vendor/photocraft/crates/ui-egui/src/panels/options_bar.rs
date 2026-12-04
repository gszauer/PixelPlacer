//! The active tool's options and any pending edit's commit and cancel buttons.

use std::ops::RangeInclusive;

use craft::behavior::{EditEvents, IconId, NumberCodec};
use craft::ui::bars::{Bar, BarKind, BarOutput};
use craft::ui::buttons::{IconButton, ToggleButton};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Gap, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Divider;
use craft::ui::form::Field;
use craft::ui::runtime::env::{Env, Label, UnitKind, WheelScope, with_env};
use craft::ui::text::{NumberField, RangeAlert};
use photocraft_paint::BrushSettings;

use super::{PhotocraftApp, Tool, Value, json};
use paint::PaintMode;

pub(crate) mod fill;
mod icon_modes;
mod navigate;
mod paint;
pub(crate) mod selection;

/// What the bar's commit and cancel buttons end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum End {
    /// The Transform Symmetry session.
    Symmetry,
    /// The live crop.
    Crop,
    /// The Perspective Crop's pending crop.
    PerspectiveCrop,
    /// The Remove or Content-Aware Move edit that waits for an answer.
    Retouch,
    /// The text being typed.
    Type,
}

/// The commit and cancel buttons of the bar and what they end.
struct Ending {
    end: End,
    commit: Label,
    cancel: Label,
}

/// Whether `tool` is one of the four type tools.
fn is_type_tool(tool: Tool) -> bool {
    matches!(tool, Tool::Type | Tool::VerticalType | Tool::HorizontalTypeMask | Tool::VerticalTypeMask)
}

/// The edit the bar's commit and cancel buttons belong to, if one is waiting. A bar carries at most one pair.
fn ending(app: &PhotocraftApp, tool: Tool) -> Option<Ending> {
    if app.ui.transform.is_some() {
        return None;
    }
    let pair = |end, commit: &str, cancel: &str| Some(Ending { end, commit: commit.to_owned().into(), cancel: cancel.to_owned().into() });
    if crate::symmetry_ui::is_open(app) {
        return pair(End::Symmetry, tl!("Commit"), tl!("Cancel"));
    }
    match tool {
        Tool::Crop if crate::crop_ui::bar::commits_shown(app) => pair(End::Crop, tl!("Commit current crop operation"), tl!("Cancel current crop operation")),
        Tool::PerspectiveCrop if crate::perspective_crop_ui::commit_shown(app) => pair(End::PerspectiveCrop, tl!("Commit"), tl!("Cancel")),
        tool if is_type_tool(tool) && app.ui.text_edit.is_some() => pair(End::Type, tl!("Commit any current edits"), tl!("Cancel any current edits")),
        tool => crate::retouch_ui::bar::pending(app, tool).map(|p| Ending { end: End::Retouch, commit: p.commit, cancel: p.cancel }),
    }
}

/// Pending edits started on the canvas change the options bar's commit and cancel buttons.
pub(crate) fn edit_key(app: &PhotocraftApp) -> Option<End> {
    ending(app, app.ui.tool).map(|ending| ending.end)
}

/// The options bar of the active tool. It is the same arrangement in every theme.
///
/// Each pass applies the commit or cancel its own bar took; a second pass of a frame applies none of the first pass's.
pub fn options_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let tool = app.ui.tool;
    let ending = ending(app, tool);
    let searching = app.ui.palette.open;
    let mut search_clicked = false;
    let mut bar = Bar::new(tl!("Options").to_owned(), BarKind::Options).gap(Gap::Inline);
    if let Some(ending) = &ending {
        bar = bar.commit_cancel(ending.commit.clone(), ending.cancel.clone());
    }
    bar = bar.trailing(|ui, _| {
        let search = IconButton::new(IconId::new("search")).label(tl!("Search")).tooltip(tl!("Search tools and commands")).selected(searching).show(ui);
        search_clicked |= search.clicked();
    });
    // A value control of the bar takes the wheel without a click, as the Mode dropdown and the fields did.
    let shown = bar.show(ui, |ui, _| with_env(ui, |set| set.wheel = Some(WheelScope::Free), |ui| body(app, ui)));
    if let Some(ending) = ending {
        answer(app, ui, tool, ending.end, &shown.output);
    }
    if search_clicked && let Err(error) = crate::menus::invoke(app, ui.ctx(), "edit.search", json!({})) {
        app.ui.status = error;
        app.ui.status_error = true;
    }
}

/// Runs the ending the bar's commit or cancel button asked for.
fn answer(app: &mut PhotocraftApp, ui: &egui::Ui, tool: Tool, end: End, out: &BarOutput) {
    match end {
        End::Symmetry => {
            if out.committed {
                crate::symmetry_ui::commit(app);
            } else if out.cancelled {
                crate::symmetry_ui::cancel(app);
            }
        }
        End::Crop => {
            if out.committed || out.cancelled {
                crate::crop_ui::bar::committed(app, out.committed);
            }
        }
        End::PerspectiveCrop => crate::perspective_crop_ui::committed(app, out),
        End::Retouch => crate::retouch_ui::bar::answer(app, tool, out.committed, out.cancelled),
        End::Type => {
            if out.committed {
                let mods = ui.input(|i| i.modifiers);
                crate::type_tool::commit_with(app, mods);
            } else if out.cancelled {
                crate::type_tool::cancel(app);
            }
        }
    }
}

/// The settings for the active edit or tool.
fn body(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    if app.ui.transform.is_some() {
        crate::transform_tool::options_bar(app, ui);
        return;
    }
    if crate::symmetry_ui::is_open(app) {
        crate::symmetry_ui::bar_members(ui);
        return;
    }
    if crate::distort_ui::options_bar(app, ui) {
        return;
    }
    let tool = app.ui.tool;
    // The bar shows the active tool's brush: switch it in before drawing, so a tool change swaps the brush with it
    // (Photoshop keeps one per tool).
    crate::paint_mouse::sync_tool_brush(app);
    if (tool.is_brushlike() && !matches!(tool, Tool::Brush | Tool::Pencil | Tool::MixerBrush | Tool::Eraser | Tool::AdjustmentBrush))
        || tool == Tool::QuickSelection
    {
        crate::brush_picker::bar_controls(ui, app, true);
        Divider::vertical().show(ui);
    }
    if matches!(tool, Tool::CloneStamp | Tool::PatternStamp | Tool::HistoryBrush | Tool::Healing | Tool::ArtHistoryBrush) {
        stamp_members(app, ui, tool);
        Divider::vertical().show(ui);
    }
    if crate::adjustment_brush::options_bar(ui, app, tool)
        || crate::eraser_ui::options_bar(ui, app, tool)
        || crate::retouch_ui::bar::options_bar(ui, app, tool)
        || crate::vector_ui::options_bar(app, ui, tool)
        || crate::analysis::bars::options(app, ui, tool)
        || crate::slice_ui::options_bar(ui, app, tool)
        || crate::frame_tool::options_bar(app, ui, tool)
        || crate::artboard_tool::options_bar(app, ui, tool)
    {
        return;
    }
    match tool {
        Tool::Crop => crate::crop_ui::bar::bar(app, ui),
        Tool::PerspectiveCrop => crate::perspective_crop_ui::options(app, ui),
        Tool::Gradient => crate::gradient_ui::bar(app, ui),
        tool if is_type_tool(tool) => crate::type_tool::options_bar(app, ui),
        _ => {}
    }
    let _ = paint::members(app, ui, tool) || selection::members(app, ui, tool);
    fill::members(app, ui);
    navigate::members(app, ui);
}

/// The Mode, Opacity and Flow of the stamp tools, Healing and Art History: the tool's own brush's, kept per tool like its
/// size. Art History has no Mode (the engine paints Normal) and no Flow.
fn stamp_members(app: &mut PhotocraftApp, ui: &mut egui::Ui, tool: Tool) {
    let brush = (*app.session.tools.brush).clone();
    // An Indexed Color document names the Clone Stamp's and the Pattern Stamp's Normal "Threshold"
    // (#12613, #12887); the other entries weren't measured there.
    let indexed = app.session.active().is_some_and(|st| st.doc.mode == photocraft_doc::ColorMode::Indexed);
    let threshold = crate::retouch_ui::clone_stamp_indexed(app) || (tool == Tool::PatternStamp && indexed);
    // Pattern Stamp's list has Behind, greyed on the Background.
    let entries = fill::mode_entries(tool, crate::brush_mode_menu::enabled(app, crate::brush_mode_menu::Item::Behind), threshold);
    if !entries.is_empty() {
        let current = if tool == Tool::Healing && app.ui.tool_options.healing_replace {
            PaintMode::HealingReplace
        } else if tool == Tool::PatternStamp && brush.behind {
            PaintMode::Behind
        } else {
            PaintMode::Blend(crate::blend_keys::brush_tool_mode(tool, brush.mode))
        };
        let picked = labelled(ui, tl!("Mode"), |ui| {
            let select = fill::mode_select(Bind::given(current), &entries);
            let select = if tool == Tool::CloneStamp { select.tooltip(tl!("Painting Mode")) } else { select };
            select.show(ui)
        });
        if let Some(mode) = picked.and_then(|shown| shown.events.value().cloned()) {
            if mode == PaintMode::HealingReplace {
                // Replace (#12101): a tool option like the painting tools' Clear, with no brush
                // value to write: the next stroke carries mode:"replace", and picking a Mode adds
                // no History step.
                app.ui.tool_options.healing_replace = true;
            } else {
                if tool == Tool::Healing {
                    // Any of the seven blend modes leaves Replace (#12101).
                    app.ui.tool_options.healing_replace = false;
                }
                let mut after = brush.clone();
                match mode {
                    PaintMode::Blend(blend) => {
                        after.mode = blend;
                        if tool == Tool::PatternStamp {
                            after.behind = false;
                        }
                    }
                    PaintMode::Behind => after.behind = true,
                    PaintMode::Clear | PaintMode::HealingReplace => {}
                }
                // A pick is one step of its own.
                crate::brush_panel::commit_keyed(app, &brush, &after, None);
            }
        }
    }
    // Both stamps use whole percents. Only Clone Stamp alerts on an out-of-range commit (#12607).
    if matches!(tool, Tool::CloneStamp | Tool::PatternStamp) {
        let clone_stamp = tool == Tool::CloneStamp;
        let (opacity, opacity_alert) = whole_percent_field(ui, tl!("Opacity"), brush.opacity, tl!("Set opacity for stroke"), clone_stamp);
        edit_brush(app, &opacity, |b, v| b.opacity = v);
        let (flow, flow_alert) = whole_percent_field(ui, tl!("Flow"), brush.flow, tl!("Set flow rate for stroke"), clone_stamp);
        edit_brush(app, &flow, |b, v| b.flow = v);
        if clone_stamp && let Some(alert) = opacity_alert.or(flow_alert) {
            crate::option_cells::range_alert(app, ui, &alert);
        }
        return;
    }
    if tool == Tool::HistoryBrush {
        let opacity = percent_field(ui, tl!("Opacity"), brush.opacity, 1.0..=100.0);
        edit_brush(app, &opacity, |b, v| b.opacity = v);
    }
    // The Art History Brush's Opacity carries the reference's tooltip (#12630), and its Pressure
    // for Opacity follows right after it, as measured (#12629).
    if tool == Tool::ArtHistoryBrush {
        let opacity = number_field_with_tip(ui, tl!("Opacity"), brush.opacity * 100.0, 1.0..=100.0, "%", Some(tl!("Set opacity for stroke")))
            .map(|percent| percent / 100.0);
        edit_brush(app, &opacity, |b, v| b.opacity = v);
        let pressure = ToggleButton::new(tl!("Always use pressure for opacity"), Bind::given(brush.pressure_opacity))
            .icon(IconId::new("target"))
            .icon_only()
            .tooltip(tl!("Always use Pressure for Opacity. When off, Brush Preset controls pressure").to_owned())
            .show(ui);
        if let Some(on) = pressure.value().copied() {
            let before = (*app.session.tools.brush).clone();
            let mut after = before.clone();
            after.pressure_opacity = on;
            let key = pressure.events.iter().find_map(|e| crate::history_keys::coalesce("brush", e));
            crate::brush_panel::commit_keyed(app, &before, &after, key);
        }
    }
    if tool == Tool::HistoryBrush {
        let flow = percent_field(ui, tl!("Flow"), brush.flow, 1.0..=100.0);
        edit_brush(app, &flow, |b, v| b.flow = v);
    }
}

/// Sends each event of a brush field to the engine, a scrub as one history step (`history_keys::coalesce`). The value
/// each event carries goes onto the brush as it is now, so events of one pass apply in order.
fn edit_brush(app: &mut PhotocraftApp, events: &EditEvents<f32>, set: impl Fn(&mut BrushSettings, f32)) {
    for event in events.iter() {
        let Some(value) = event.landed() else { continue };
        let before = (*app.session.tools.brush).clone();
        let mut after = before.clone();
        set(&mut after, *value);
        crate::brush_panel::commit_keyed(app, &before, &after, crate::history_keys::coalesce("brush", event));
    }
}

/// `add` captioned with `label` as a field: the label sits beside the control and a drag on it scrubs a number field.
/// `None` when the body did not run. `add` can run twice in a pass (the measuring run, then the real one).
pub(super) fn labelled<R>(ui: &mut egui::Ui, label: &str, mut add: impl FnMut(&mut egui::Ui) -> R) -> Option<R> {
    Field::new(label.to_owned()).show(ui, |ui, _| add(ui)).inner
}

/// A check box named `label` over `value`.
pub(super) fn check(ui: &mut egui::Ui, label: &str, value: Bind<'_, bool>) {
    Checkbox::new(value).label(label.to_owned()).show(ui);
}

/// A number field named `label` over `value` (in `unit` when it is not empty), limited to `range`. The events of this
/// pass carry the edited value; an emptied field gives none.
pub(super) fn number_field(ui: &mut egui::Ui, label: &str, value: f32, range: RangeInclusive<f64>, unit: &'static str) -> EditEvents<f32> {
    number_field_with_tip(ui, label, value, range, unit, None)
}

/// [`number_field`] with `tip` as the field's tooltip when there is one.
fn number_field_with_tip(ui: &mut egui::Ui, label: &str, value: f32, range: RangeInclusive<f64>, unit: &'static str, tip: Option<&str>) -> EditEvents<f32> {
    let events = labelled(ui, label, |ui| {
        let field = NumberField::new(label.to_owned(), Bind::given(Some(f64::from(value)))).range(range.clone()).scrub_by_label();
        let field = if unit.is_empty() { field } else { field.unit(unit) };
        let field = match tip {
            Some(tip) => field.tooltip(tip.to_owned()),
            None => field,
        };
        field.show(ui).events.clone()
    });
    events.unwrap_or_default().filter_map(|v| v.map(|v| v as f32))
}

/// A percent field over a fraction `fraction` (0.5 shows as 50 %); its events carry fractions. `range` is in percent.
pub(super) fn percent_field(ui: &mut egui::Ui, label: &str, fraction: f32, range: RangeInclusive<f64>) -> EditEvents<f32> {
    number_field(ui, label, fraction * 100.0, range, "%").map(|percent| percent / 100.0)
}

/// A whole-percent field 1–100 over a fraction, with a tooltip. Its edits carry fractions and a typed clamp reports
/// the range. When the caller shows that report, use the localized percent symbol next to each bound.
fn whole_percent_field(ui: &mut egui::Ui, label: &str, fraction: f32, tip: &str, show_range_alert: bool) -> (EditEvents<f32>, Option<RangeAlert>) {
    let percent = f64::from((fraction * 100.0).round());
    let (events, alert) = labelled(ui, label, |ui| {
        let codec = NumberCodec::new(Env::of(ui).units().reader(None), 0);
        let field = NumberField::new(label.to_owned(), Bind::given(Some(percent)))
            .range(1.0..=100.0)
            .scrub_by_label()
            .step(1.0)
            .commit_decimals(0)
            .codec(codec)
            .tooltip(tip.to_owned());
        let field = if show_range_alert { field.unit_kind(UnitKind::Percent) } else { field.unit("%") };
        let shown = field.show(ui);
        (shown.edit.events, shown.out_of_range)
    })
    .unwrap_or_default();
    (events.filter_map(|v| v.map(|v| v.round() as f32 / 100.0)), alert)
}

/// The `layer.setProps` edit of a Layers panel Opacity or Fill (`key`) field at `pct` percent. A drag of the pop-up
/// slider carries its history step's `coalesce` key, so it is one step, as in Photoshop.
pub(super) fn pct_action(target: &Value, key: &str, pct: f32, coalesce: Option<String>) -> (String, Value) {
    let mut p = target.clone();
    p[key] = json!(pct / 100.0);
    if let Some(key) = coalesce {
        p["coalesce"] = json!(key);
    }
    ("layer.setProps".into(), p)
}

#[cfg(test)]
#[path = "../pattern_stamp_opacity_flow_tests.rs"]
mod pattern_stamp_opacity_flow_tests;

#[cfg(test)]
#[path = "../clone_stamp_fields_tests.rs"]
mod clone_stamp_fields_tests;

#[cfg(test)]
#[path = "art_history_bar_controls_tests.rs"]
mod art_history_bar_controls_tests;

#[cfg(test)]
#[path = "../healing_mode_menu_tests.rs"]
mod healing_mode_menu_tests;
