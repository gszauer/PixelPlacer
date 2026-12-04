//! A compact row of square icon buttons for mutually exclusive toolbar modes.

use craft::behavior::{Flow, Metrics, NavShape, PartKey, Roving, Sense, Value};
use craft::ui::buttons::IconButton;
use craft::ui::contract::{Access, Bind, BindMut, Common, Component, Cx, Edit as _, EditResponse, Entry, MeasureCx, Name, PaintUi, PartsCx, Props as _, Role, SetPosition};
use craft::ui::runtime::env::Label;
use craft::ui::style::{ComponentStyle, Flags, FocusLook, StyleCx};

const MODE: PartKey = PartKey::new("mode");

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
pub(super) struct ModesStyle {
    #[style(metrics)]
    metrics: Metrics,
    #[style(focus)]
    focus: FocusLook,
    side: f32,
    gap: f32,
}

#[derive(Component)]
#[component(unregistered)]
pub(super) struct IconModes<'a, T: Value + 'static> {
    #[common]
    common: Common,
    value: Bind<'a, T>,
    entries: &'a [Entry<T>],
}

impl<'a, T: Value> IconModes<'a, T> {
    pub(super) fn new(label: Label, value: Bind<'a, T>, entries: &'a [Entry<T>]) -> Self {
        Self { common: Common::new(), value, entries }.label(label)
    }
}

impl<T: Value> Component for IconModes<'_, T> {
    const ROLE: Role = Role::RADIO_GROUP;
    const OVERLAYS: bool = false;
    type Style = ModesStyle;
    type Output = EditResponse<T>;

    fn style(cx: &StyleCx<'_>, _: IconModesStyleKey<T>) -> ModesStyle {
        ModesStyle { metrics: Metrics::new(), focus: cx.focus_look(), side: cx.control().height, gap: cx.tokens.space.gap.tight }
    }

    fn measure(&mut self, cx: &MeasureCx<'_, Self>) -> egui::Vec2 {
        let count = self.entries.len() as f32;
        egui::vec2(count * cx.style.side + (count - 1.0).max(0.0) * cx.style.gap, cx.style.side)
    }

    fn parts(&mut self, rect: egui::Rect, cx: &mut PartsCx<'_, Self>) {
        let flow = Flow::new(rect, cx.flow.is_rtl());
        for (i, entry) in self.entries.iter().enumerate() {
            let cell = flow.span(i as f32 * (cx.style.side + cx.style.gap), cx.style.side);
            let selected = entry.value() == cx.value();
            let part = cx.part(MODE.at(i as u64), cell).sense(Sense::CLICK | Sense::FOCUS).focusable().tooltip(entry.label().clone());
            if selected {
                part.flags(Flags::CHECKED).selected();
            }
        }
        cx.roving(Roving::new(NavShape::Flat));
    }

    fn bind(&mut self) -> Option<BindMut<'_, T>> {
        Some(self.value.reborrow())
    }

    fn update(&mut self, cx: &mut Cx<'_, Self>) {
        for (i, entry) in self.entries.iter().enumerate() {
            if let Some(value) = entry.value()
                && Some(value) != cx.value()
                && cx.part_activated(MODE.at(i as u64)).is_some()
            {
                cx.set(value.clone());
            }
        }
    }

    fn access(&self, access: &mut Access, cx: &Cx<'_, Self>) {
        for (i, entry) in self.entries.iter().enumerate() {
            let node = access.node(MODE.at(i as u64), Role::RADIO_BUTTON);
            node.name = Name::Text(cx.env.resolve(entry.label()).as_str().to_owned());
            node.position = Some(SetPosition::new(i).of(self.entries.len()));
        }
    }

    fn paint(&mut self, ui: &mut PaintUi<'_>, _: &Cx<'_, Self>) {
        for (i, entry) in self.entries.iter().enumerate() {
            if let Some(icon) = entry.icon_spec() {
                ui.face(MODE.at(i as u64), IconButton::new(icon.clone()).label(entry.label().clone()));
            }
        }
    }

    fn finish(self, cx: Cx<'_, Self>) -> Self::Output {
        cx.edit_response()
    }
}
