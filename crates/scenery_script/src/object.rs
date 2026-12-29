//! [`Object`]: what to draw, kept as data until it is added to a scene,
//! and a handle to it after.
use std::fmt;
use std::mem::discriminant;

use scenery_2d::World as Canvas;
use scenery_expr::Expr;
use scenery_motiongfx::canvas::{
    Circle, Handle, Line, Node2d, Point, Scene, Text, TextAlign, Tip,
};
use scenery_motiongfx::expr::ExprValue;
use scenery_motiongfx::{Animate, Source, World};

use crate::Error;
use crate::animation::{Animatable, Axis, FromFixed};

/// A kind of object and the properties set on it. Copying one is cheap and
/// makes an independent object, so scripts can reuse and vary them.
#[derive(Clone)]
pub struct Object {
    kind: Kind,
    /// At most one of each property.
    properties: Vec<Property>,
}

impl fmt::Debug for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Object")
            .field("kind", &self.kind())
            .field("properties", &self.properties)
            .finish()
    }
}

/// What an object is, with what it can't be made without.
#[derive(Clone)]
pub(crate) enum Kind {
    /// The script's scene, whose state is in [`Script`](crate::Script).
    Scene,
    Circle {
        radius: Expr,
    },
    Line {
        start: Expr,
        end: Expr,
    },
    Text {
        content: Expr,
    },
    TextStyle,
    Tip(Tip),
    /// An object in the scene, which has no properties of its own here.
    Added(Added),
}

/// An object in the scene.
#[derive(Clone, Copy)]
pub(crate) enum Added {
    Circle(Handle<Circle>),
    Line(Handle<Line>),
    Text(Handle<Text>),
}

/// One property, checked when it was set.
#[derive(Clone, Debug)]
pub(crate) enum Property {
    Position(Expr),
    Scale(Expr),
    Rotation(Expr),
    Opacity(Expr),
    Fill(Expr),
    Stroke { color: Expr, width: Expr },
    LineDash(Vec<f64>),
    StartTip(Tip),
    EndTip(Tip),
    EndOffset(Expr),
    Reveal(Expr),
    FontSize(Expr),
    Align(TextAlign),
    TabularNumbers(Expr),
}

impl Property {
    /// The function that sets it.
    fn name(&self) -> &'static str {
        match self {
            Self::Position(_) => "position",
            Self::Scale(_) => "scale",
            Self::Rotation(_) => "rotation",
            Self::Opacity(_) => "opacity",
            Self::Fill(_) => "fill",
            Self::Stroke { .. } => "stroke",
            Self::LineDash(_) => "line_dash",
            Self::StartTip(_) => "start_tip",
            Self::EndTip(_) => "end_tip",
            Self::EndOffset(_) => "end_offset",
            Self::Reveal(_) => "reveal",
            Self::FontSize(_) => "font_size",
            Self::Align(_) => "align",
            Self::TabularNumbers(_) => "tabular_numbers",
        }
    }

    /// Whether everything that is drawn has it.
    fn is_shared(&self) -> bool {
        matches!(
            self,
            Self::Position(_)
                | Self::Scale(_)
                | Self::Rotation(_)
                | Self::Opacity(_)
                | Self::Stroke { .. }
        )
    }
}

impl Kind {
    fn has(&self, property: &Property) -> bool {
        use Property as P;
        match self {
            Self::Scene | Self::Tip(_) | Self::Added(_) => false,
            Self::Circle { .. } => {
                property.is_shared() || matches!(property, P::Fill(_))
            }
            Self::Line { .. } => {
                property.is_shared()
                    || matches!(
                        property,
                        P::LineDash(_)
                            | P::StartTip(_)
                            | P::EndTip(_)
                            | P::EndOffset(_)
                            | P::Reveal(_)
                    )
            }
            Self::Text { .. } => {
                property.is_shared() || Self::TextStyle.has(property)
            }
            Self::TextStyle => matches!(
                property,
                P::Fill(_)
                    | P::Opacity(_)
                    | P::FontSize(_)
                    | P::Align(_)
                    | P::TabularNumbers(_)
            ),
        }
    }
}

impl Object {
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            properties: Vec::new(),
        }
    }

    /// What it is, for messages: "a circle".
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self.kind {
            Kind::Scene => "a scene",
            Kind::Circle { .. } | Kind::Added(Added::Circle(_)) => {
                "a circle"
            }
            Kind::Line { .. } | Kind::Added(Added::Line(_)) => {
                "a line"
            }
            Kind::Text { .. } | Kind::Added(Added::Text(_)) => {
                "a text object"
            }
            Kind::TextStyle => "a text style",
            Kind::Tip(_) => "a tip",
        }
    }

    pub(crate) fn is_scene(&self) -> bool {
        matches!(self.kind, Kind::Scene)
    }

    /// The tip, if it is one.
    pub(crate) fn as_tip(&self) -> Option<Tip> {
        match self.kind {
            Kind::Tip(tip) => Some(tip),
            _ => None,
        }
    }

    /// Set `property`, replacing an earlier value.
    pub(crate) fn with(
        mut self,
        property: Property,
    ) -> Result<Self, Error> {
        if matches!(self.kind, Kind::Added(_)) {
            return Err(Error::AlreadyAdded(self.kind()));
        }
        if !self.kind.has(&property) {
            return Err(Error::Property {
                object: self.kind(),
                property: property.name().into(),
            });
        }
        let which = discriminant(&property);
        self.properties.retain(|set| discriminant(set) != which);
        self.properties.push(property);
        Ok(self)
    }

    /// Set every property set on `style`, or `None` if it isn't a style.
    pub(crate) fn with_style(
        self,
        style: Self,
    ) -> Option<Result<Self, Error>> {
        matches!(style.kind, Kind::TextStyle).then(|| {
            style.properties.into_iter().try_fold(self, Self::with)
        })
    }

    /// Its property `name` in `scene`, to follow and to animate.
    pub(crate) fn property(
        &self,
        name: &str,
        scene: &Scene,
    ) -> Result<(Expr, Animatable), Error> {
        let object = self.kind();
        if let Kind::Added(added) = self.kind {
            return added.property(name, scene).ok_or_else(|| {
                let property = name.into();
                Error::Property { object, property }
            });
        }
        let property = name.into();
        Err(match self.kind {
            Kind::Scene | Kind::TextStyle | Kind::Tip(_) => {
                Error::Property { object, property }
            }
            _ => Error::NotAdded { object, property },
        })
    }

    /// Add it to `scene`, and give it as it is there.
    pub(crate) fn add_to(
        self,
        scene: &mut Scene,
    ) -> Result<Self, Error> {
        use Property as P;
        // `with` let in only properties the kind has, so each last arm
        // is never reached.
        let name = self.kind();
        let properties = self.properties.into_iter();
        let added = match self.kind {
            Kind::Circle { radius } => {
                Added::Circle(scene.add(properties.fold(
                    Circle::new(radius),
                    |circle, property| match property {
                        P::Position(point) => circle.position(point),
                        P::Scale(scale) => circle.scale(scale),
                        P::Rotation(angle) => circle.rotation(angle),
                        P::Opacity(opacity) => {
                            circle.opacity(opacity)
                        }
                        P::Fill(color) => circle.fill(color),
                        P::Stroke { color, width } => {
                            circle.stroke(color, width)
                        }
                        _ => circle,
                    },
                )))
            }
            Kind::Line { start, end } => {
                Added::Line(scene.add(properties.fold(
                    Line::new(start, end),
                    |line, property| match property {
                        P::Position(point) => line.position(point),
                        P::Scale(scale) => line.scale(scale),
                        P::Rotation(angle) => line.rotation(angle),
                        P::Opacity(opacity) => line.opacity(opacity),
                        P::Stroke { color, width } => {
                            line.stroke(color, width)
                        }
                        P::LineDash(lengths) => {
                            line.line_dash(lengths)
                        }
                        P::StartTip(tip) => line.start_tip(tip),
                        P::EndTip(tip) => line.end_tip(tip),
                        P::EndOffset(offset) => {
                            line.end_offset(offset)
                        }
                        P::Reveal(part) => line.reveal(part),
                        _ => line,
                    },
                )))
            }
            Kind::Text { content } => {
                Added::Text(scene.add(properties.fold(
                    Text::new(content),
                    |text, property| match property {
                        P::Position(point) => text.position(point),
                        P::Scale(scale) => text.scale(scale),
                        P::Rotation(angle) => text.rotation(angle),
                        P::Opacity(opacity) => text.opacity(opacity),
                        P::Fill(color) => text.fill(color),
                        P::Stroke { color, width } => {
                            text.stroke(color, width)
                        }
                        P::FontSize(size) => text.font_size(size),
                        P::Align(align) => text.align(align),
                        P::TabularNumbers(on) => {
                            text.tabular_numbers(on)
                        }
                        _ => text,
                    },
                )))
            }
            Kind::Added(_) => return Err(Error::AlreadyAdded(name)),
            Kind::Scene | Kind::TextStyle | Kind::Tip(_) => {
                return Err(Error::NotDrawn(name));
            }
        };
        Ok(Self::new(Kind::Added(added)))
    }
}

impl Added {
    fn property(
        self,
        name: &str,
        scene: &Scene,
    ) -> Option<(Expr, Animatable)> {
        match self {
            Self::Circle(circle) => Some(match name {
                "radius" => read(circle.radius(), scene),
                "fill" => read(circle.fill(), scene),
                "stroke_color" => read(circle.stroke_color(), scene),
                "stroke_width" => read(circle.stroke_width(), scene),
                _ => return shared(circle, name, scene),
            }),
            Self::Line(line) => Some(match name {
                "start" => {
                    let (x, y) = (line.start_x(), line.start_y());
                    read_point(line.start(), x, y, scene)
                }
                "end" => {
                    let (x, y) = (line.end_x(), line.end_y());
                    read_point(line.end(), x, y, scene)
                }
                "end_offset" => read(line.end_offset(), scene),
                "reveal" => read(line.reveal(), scene),
                "stroke_color" => read(line.stroke_color(), scene),
                "stroke_width" => read(line.stroke_width(), scene),
                _ => return shared(line, name, scene),
            }),
            Self::Text(text) => Some(match name {
                "content" => read(text.content(), scene),
                "font_size" => read(text.font_size(), scene),
                "fill" => read(text.fill(), scene),
                "stroke_color" => read(text.stroke_color(), scene),
                "stroke_width" => read(text.stroke_width(), scene),
                _ => return shared(text, name, scene),
            }),
        }
    }
}

/// A property that every object has.
fn shared<T: Node2d>(
    object: Handle<T>,
    name: &str,
    scene: &Scene,
) -> Option<(Expr, Animatable)> {
    Some(match name {
        "position" => {
            let (x, y) = (object.position_x(), object.position_y());
            read_point(object.position(), x, y, scene)
        }
        "scale" => read(object.scale(), scene),
        "rotation" => read(object.rotation(), scene),
        "opacity" => read(object.opacity(), scene),
        _ => return None,
    })
}

/// A property holding a `T`, which scripts can follow and animate.
trait Readable<T>:
    Animate<Canvas, Value = T>
    + Source<World<Canvas>, Value = T>
    + Copy
    + Send
    + Sync
    + 'static
{
}
impl<T, P> Readable<T> for P where
    P: Animate<Canvas, Value = T>
        + Source<World<Canvas>, Value = T>
        + Copy
        + Send
        + Sync
        + 'static
{
}

/// `property` as an expression, and what animates it.
fn read<T: ExprValue + FromFixed>(
    property: impl Readable<T>,
    scene: &Scene,
) -> (Expr, Animatable) {
    let animatable =
        Animatable::new(move |value: T| property.to(value));
    (scene.expr(property), animatable)
}

/// [`read`] a point, whose `x` and `y` are also properties.
fn read_point(
    point: impl Readable<Point>,
    x: impl Readable<f64>,
    y: impl Readable<f64>,
    scene: &Scene,
) -> (Expr, Animatable) {
    let (expr, animatable) = read(point, scene);
    let animatable =
        animatable.with_parts(move |axis, scene| match axis {
            Axis::X => read(x, scene),
            Axis::Y => read(y, scene),
        });
    (expr, animatable)
}
