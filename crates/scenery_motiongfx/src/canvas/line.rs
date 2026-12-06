//! [`Line`]: straight lines, optionally dashed, trimmed or with tips.
use super::{
    Cap, Color, Join, LineTip, Model2d, Node2d, Object, Point, Spawn,
    Strokable,
};
use crate::Input;
use std::sync::Arc;

type LineKind = scenery_2d::Line;

/// A straight line between two points, in its own frame (the canvas's
/// unless it is moved or attached). Create one with [`Line::new`]; add an
/// arrowhead or dot with `start_tip`/`end_tip`. In the world it is a
/// [`scenery_2d::Line`].
#[derive(Debug)]
pub enum Line {}

impl Node2d for Line {
    type Kind = LineKind;
}

impl Line {
    /// A white line from `start` to `end` (fixed points, or sources to
    /// follow).
    pub fn new<M: Model2d>(
        start: impl Into<Input<M, Point>>,
        end: impl Into<Input<M, Point>>,
    ) -> Object<Self, M> {
        Spawn::<Self>::object(LineKind::new(Point::ZERO, Point::ZERO))
            .start(start)
            .end(end)
    }
}

impl<M: Model2d> Object<Line, M> {
    /// Draw `tip` at the start, in the line's colour, pointing away from
    /// the line; the line stops where the tip begins.
    pub fn start_tip(mut self, tip: LineTip) -> Self {
        self.state_mut().kind.start_tip = Some(tip);
        self
    }
    /// Draw `tip` at the end; see [`start_tip`](Self::start_tip).
    pub fn end_tip(mut self, tip: LineTip) -> Self {
        self.state_mut().kind.end_tip = Some(tip);
        self
    }
}

super::object::stroke!(Line);
super::object::stroke_options!(Line);

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Line, LineKind;
    set start: Point => new(start);
    set end: Point => new(end);
    get stroke: Color => new(stroke) shared;
    set stroke_width: f64 => new(stroke_width) shared;
    get line_cap: Cap => discrete(line_cap);
    get line_join: Join => discrete(line_join);
    /// Set how much of the line is drawn, from 0 (none) to 1 (all, the
    /// default), starting at `start`: fixed, or a source to follow.
    set reveal: f64 => new(reveal);
    /// Set the dash pattern, alternating dash and gap lengths (empty for
    /// a solid line): fixed, or a source to follow.
    set line_dash: Arc<[f64]> => discrete(line_dash);
    set dash_offset: f64 => new(dash_offset);
    set start_offset: f64 => new(start_offset);
    set end_offset: f64 => new(end_offset);
    get start_x: f64 => new(start.x);
    get start_y: f64 => new(start.y);
    get end_x: f64 => new(end.x);
    get end_y: f64 => new(end.y);
);

impl Strokable for Line {
    type Stroke = fields::stroke::Marker;
    type StrokeWidth = fields::stroke_width::Marker;
}
