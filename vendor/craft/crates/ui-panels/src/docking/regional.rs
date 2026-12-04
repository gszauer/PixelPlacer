//! A pane's central tab target and four split targets. Painting and hit testing use the same polygons.
use craft_behavior::DockSide;
use egui::{Color32, Context, LayerId, Pos2, Rect, Shape, Stroke};

/// A tab target centered inside four directional split targets.
pub struct DockRegion {
    rect: Rect,
    middle: Rect,
    rtl: bool,
}

impl DockRegion {
    /// The five regions of a pane in screen coordinates.
    pub fn new(rect: Rect, rtl: bool) -> Self {
        Self { rect, middle: Rect::from_center_size(rect.center(), rect.size() * 0.5), rtl }
    }

    /// The docking side at the pointer, mirrored in right-to-left layouts.
    pub fn side(&self, point: Pos2) -> Option<DockSide> {
        let r = self.rect;
        if !r.is_positive() || !r.contains(point) {
            return None;
        }
        if self.middle.contains(point) {
            return Some(DockSide::Center);
        }
        let delta = point - r.center();
        Some(if delta.x.abs() * r.height() >= delta.y.abs() * r.width() {
            if (delta.x < 0.0) != self.rtl { DockSide::Start } else { DockSide::End }
        } else if delta.y < 0.0 {
            DockSide::Top
        } else {
            DockSide::Bottom
        })
    }

    /// The framework's drag marker emphasizes the same edge as the polygon.
    pub(super) fn mark(&self, side: DockSide) -> crate::runtime::drag::DropMark {
        use crate::runtime::drag::DropMark;
        let r = self.rect;
        match side {
            DockSide::Center => DropMark::Into(self.middle),
            DockSide::Top => DropMark::line(r.left_top(), r.right_top()),
            DockSide::Bottom => DropMark::line(r.left_bottom(), r.right_bottom()),
            side if (side == DockSide::Start) != self.rtl => DropMark::line(r.left_top(), r.left_bottom()),
            _ => DropMark::line(r.right_top(), r.right_bottom()),
        }
    }

    /// Draws the available targets, highlighting the one under the pointer.
    pub fn paint(&self, ctx: &Context, layer: LayerId, hovered: Option<DockSide>, allowed: impl Fn(DockSide) -> bool) {
        let painter = ctx.layer_painter(layer).with_clip_rect(self.rect);
        let accent = crate::style::StyleCx::with_root(ctx, |style| crate::style::rgba_color(style.tokens.color.accent.solid));
        let outline = Stroke::new(1.0, Color32::from_white_alpha(110));
        let corners = |r: Rect| [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
        let outer = corners(self.rect.shrink(0.5));
        let inner = corners(self.middle);
        let sides = if self.rtl {
            [DockSide::Top, DockSide::Start, DockSide::Bottom, DockSide::End]
        } else {
            [DockSide::Top, DockSide::End, DockSide::Bottom, DockSide::Start]
        };
        let draw = |side, points| {
            if allowed(side) {
                let fill = if hovered == Some(side) { accent.gamma_multiply(0.42) } else { Color32::from_black_alpha(32) };
                let stroke = if hovered == Some(side) { Stroke::new(1.0, accent) } else { outline };
                painter.add(Shape::convex_polygon(points, fill, stroke));
            }
        };
        for (i, side) in sides.into_iter().enumerate() {
            let j = (i + 1) % 4;
            draw(side, vec![outer[i], outer[j], inner[j], inner[i]]);
        }
        draw(DockSide::Center, inner.to_vec());
    }
}
