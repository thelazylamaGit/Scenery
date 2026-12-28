//! 2D objects to animate: rectangles, circles, triangles, chevrons, lines,
//! paths, text and the camera, stored in a [`scenery_2d::World`].
//!
//! Build objects with their constructors and setters (`Circle::new(10.0)
//! .fill(..)`), add them to a [`Scene`], and animate the fields their
//! [`Handle`]s return. Each setter takes a fixed value or a signal,
//! computed value or property to follow:
//!
//! ```
//! use motiongfx::prelude::{ease, ms};
//! use scenery_motiongfx::canvas::prelude::*;
//!
//! let radius = signal(10.0);
//! let mut scene = Scene::new();
//! let circle = scene.add(Circle::new(&radius)
//!     .position(radius.map(|r| (r * 2.0, 0.0))));
//! let mut compiled = scene.compile([radius.to(20.0).ease(ease::linear)]);
//! compiled.sample(ms(500));
//! assert_eq!(compiled[circle.radius()], 15.0);
//! assert_eq!(compiled[circle.position()], Point::new(30.0, 0.0));
//! ```
//!
//! Every object, including a camera, is a node of the world's hierarchy,
//! with a transform and an opacity of its own. `.child(..)` on a builder
//! adds one object, an array or a tuple under it when it is added. Use
//! `scene.add_to(parent, ..)` when you need the children's handles. Children
//! move, turn, scale and fade with their parent; a [`Group`] draws nothing
//! and holds other nodes. [`Painter`] updates and paints a sampled world;
//! [`PaintedScene`] makes a compiled scene a `scenery_render::Movie`.
//!
//! Reusable components use [`component`] with an explicit shape or group
//! as their root. Inside its closure, `scene.add(..)` adds under that root.
//! Adding a component returns the closure's output; its [`Component`]
//! placement setters change the root's description.

pub use kurbo::{
    Affine, BezPath, Cap, Join, Point, Rect, RoundedRectRadii, Size,
    Vec2,
};
pub use peniko::{Color, Gradient};

/// A gradient fills the object as given; see `.gradient(..)` on filled
/// shapes.
impl<M: 'static> From<Gradient>
    for crate::Input<M, Option<std::sync::Arc<Gradient>>>
{
    fn from(gradient: Gradient) -> Self {
        Self::from(Some(std::sync::Arc::new(gradient)))
    }
}
pub use scenery_2d::scenery_text::{
    FIRA_SANS_BOLD, FIRA_SANS_BOLD_ITALIC, FIRA_SANS_ITALIC,
    FIRA_SANS_REGULAR, FontFamily, fonts,
};
pub use scenery_2d::scenery_text::{
    FontStyle, FontWeight, SelectionError, TextAlign, TextRange,
};
pub use scenery_2d::{
    Feather, Mask, NodeId, Shadow, Tip, Transform, Trim, anchor,
};

/// A 2D scene being built: add objects, then `compile` it with its
/// animations.
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::{Circle, Fillable, Scene, colors};
/// use scenery_motiongfx::Animate;
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(10.0));
/// let mut compiled = scene.compile([
///     dot.position_x().to(100.0).over(ms(500)),
///     dot.fill_to(colors::ORANGE),
/// ]);
/// compiled.sample(ms(250));
/// ```
pub type Scene = crate::Scene<scenery_2d::World>;
/// One animation in a 2D scene: a change, group or wait. Pass a list of
/// them to `scene.compile(..)`, or combine them with `chain`/`all`/`any`/
/// `flow`.
pub type Animation = crate::Animation<scenery_2d::World>;
/// The result of `scene.compile(..)`: the scene with its baked timeline,
/// ready to sample at any time.
pub type CompiledScene = crate::CompiledScene<scenery_2d::World>;
/// A value calculated from signals or other values in a 2D scene, such as
/// `Computed<f64>`; `M` is the scene's model.
pub type Computed<T, M = scenery_2d::World> =
    crate::Computed<crate::World<M>, T>;

/// A model that contains a 2D world. [`scenery_2d::World`] is one; a model
/// that combines 2D with other kinds of objects implements this to expose
/// its world, and can then use every 2D object.
pub trait Model2d: 'static {
    /// The 2D objects.
    fn canvas(&self) -> &scenery_2d::World;
    /// The 2D objects, mutably.
    fn canvas_mut(&mut self) -> &mut scenery_2d::World;
}

impl Model2d for scenery_2d::World {
    #[inline]
    fn canvas(&self) -> &scenery_2d::World {
        self
    }
    #[inline]
    fn canvas_mut(&mut self) -> &mut scenery_2d::World {
        self
    }
}

mod animated_chart;
mod axes;
mod background;
mod camera;
mod chart;
mod chart_view;
mod chevron;
mod circle;
pub mod colors;
mod component;
pub mod fields;
#[cfg(feature = "layout")]
mod flip;
mod font;
mod grid;
mod group;
mod handle;
mod input;
#[cfg(feature = "layout")]
mod layout;
mod legend;
mod line;
mod line_chart;
#[cfg(feature = "math")]
pub mod math;
mod node;

/// MotionGfx marker for interpolation supplied by the canvas adapter.
#[derive(Debug)]
pub enum CanvasInterp {}

macro_rules! defaults {
    ($marker:ty; $($value:ty),+) => {
        $(impl crate::DefaultInterpolation for $value {
            type Marker = $marker;
        })+
    };
}

defaults!(peniko_motiongfx::Peniko; Point, Vec2, Size, Rect, RoundedRectRadii, Color);
defaults!(CanvasInterp; Feather, Shadow, FontWeight);
#[cfg(feature = "layout")]
defaults!(CanvasInterp; Layout, Insets, scenery_2d::LayoutShift);
mod object;
mod paint;
mod path;
mod rectangle;
pub mod scale;
mod shadow;
mod style;
#[cfg(feature = "math")]
pub use math::Math;
mod text;
mod triangle;

pub use animated_chart::{
    AnimatedAxis, AnimatedPlot, PlotEdge, Tick, TickLook, Ticks,
};
pub use axes::Axes;
pub use camera::Camera;
pub use chart::{Axis, Plot, Side};
#[doc(hidden)]
pub use chart_view::RangeInterp;
pub use chart_view::{
    ChartFitError, ChartView, ChartViewHandle, FitY, SmoothZoom, Zoom,
};
#[cfg(feature = "time")]
pub use chart_view::{date, dates};
pub use chevron::Chevron;
pub use circle::Circle;
pub use component::{
    Component, ComponentDefinition, ComponentScene, component,
};
pub use grid::{Grid, GridHandle, GridLines, GridZoom};
pub use group::Group;
pub use handle::{Handle, Node2d};
#[cfg(feature = "layout")]
pub use kurbo::Insets;
#[cfg(feature = "layout")]
pub use layout::{LayoutField, LayoutTarget, Layoutable};
pub use legend::{
    Legend, LegendEntry, LegendEntryHandle, LegendHandle,
};
pub use line::Line;
pub use line_chart::{
    ChartAxis, ChartFollowError, Follow, IntoLineSeries, LineChart,
    LineChartHandle, LineSeries, LineSeriesHandle, SeriesTip,
};
pub use node::{
    Fillable, GradientFillable, LineCaps, LineJoins, Strokable,
    Transformable,
};
pub use object::{Object, Spawn};
pub use paint::{PaintedScene, Painter};
pub use path::Path;
pub use rectangle::Rectangle;
#[cfg(feature = "layout")]
pub use scenery_2d::{Align, Direction, Justify, Layout};
pub use shadow::{ShadowField, ShadowId, ShadowTarget, Shadowable};
pub use style::ApplyStyle;
pub use text::{
    SelectionId, SelectionTargetError, SplitText, Text,
    TextSelection, TextSelectionHandle, TextStyle, selection_fields,
};
pub use triangle::Triangle;

/// The types most 2D scenes use: `use scenery_motiongfx::canvas::prelude::*;`.
pub mod prelude {
    #[cfg(feature = "layout")]
    pub use super::{Align, Insets, Justify, Layout, Layoutable};
    pub use super::{
        Animation, BezPath, Camera, Cap, ChartAxis, Chevron, Circle,
        Color, CompiledScene, Component, FIRA_SANS_BOLD,
        FIRA_SANS_BOLD_ITALIC, FIRA_SANS_ITALIC, Feather, Fillable,
        FontFamily, FontStyle, FontWeight, Gradient,
        GradientFillable, Group, Handle, Join, Legend, Line,
        LineCaps, LineChart, LineJoins, LineSeries, Mask, Model2d,
        Node2d, Path, Point, Rect, Rectangle, RoundedRectRadii,
        Scene, Shadow, Shadowable, Size, Strokable, Text, TextAlign,
        TextStyle, Tip, Transformable, Triangle, Trim, Vec2,
        component, fonts,
    };
    #[cfg(feature = "math")]
    pub use super::{
        Math,
        math::{Append, Morph, Replacement},
    };
    pub use crate::{
        Animate, Input, Signal, Spring, all, any, chain, computed,
        flow, marker, signal, wait,
    };
}
