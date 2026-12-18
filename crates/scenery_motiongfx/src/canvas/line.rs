//! [`Line`]: straight lines, optionally dashed, trimmed or with tips.
use super::{Model2d, Node2d, Object, Point, Spawn, Tip};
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
    pub fn start_tip(mut self, tip: Tip) -> Self {
        self.state_mut().kind.start_tip = Some(Box::new(tip));
        self
    }
    /// Draw `tip` at the end; see [`start_tip`](Self::start_tip).
    pub fn end_tip(mut self, tip: Tip) -> Self {
        self.state_mut().kind.end_tip = Some(Box::new(tip));
        self
    }
}

super::fields::properties!(Line {
    impl Strokable;
    impl LineCaps;
    impl LineJoins;

    start: Point,
    end: Point,
    /// Set how much of the line is drawn, from 0 (none) to 1 (all, the
    /// default), starting at `start`: fixed, or a source to follow.
    reveal: f64,
    /// Set the dash pattern, alternating dash and gap lengths (empty for
    /// a solid line): fixed, or a source to follow.
    #[discrete]
    line_dash: Arc<[f64]>,
    dash_offset: f64,
    start_offset: f64,
    end_offset: f64,
    start_x: f64 => start.x,
    start_y: f64 => start.y,
    end_x: f64 => end.x,
    end_y: f64 => end.y,
});
