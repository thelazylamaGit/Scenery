//! [`Object`]: what to draw, kept as data until it is added to a scene.
use std::fmt;
use std::mem::discriminant;
use std::sync::{Arc, OnceLock};

use scenery_2d::World as Canvas;
use scenery_expr::{Expr, Type};
use scenery_motiongfx::canvas::{
    Circle, Handle, Line, Node2d, Point, Scene, Text, TextAlign, Tip,
};
use scenery_motiongfx::expr::ExprValue;
use scenery_motiongfx::{Animate, Source, World};

use crate::Error;
use crate::animation::{Animatable, Axis, FromFixed};

/// A kind of object and the properties set on it.
///
/// Every copy is the same object, so all of them are in the scene once one
/// is added. Setting a property makes another object, so scripts can reuse
/// and vary them.
#[derive(Clone)]
pub struct Object {
    kind: Kind,
    /// At most one of each property.
    properties: Vec<Property>,
    /// Itself in the scene, once it is added.
    added: Arc<OnceLock<Added>>,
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

impl Object {
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            properties: Vec::new(),
            added: Arc::default(),
        }
    }

    /// Its type.
    #[must_use]
    pub fn object_type(&self) -> ObjectType {
        match self.kind {
            Kind::Scene => ObjectType::Scene,
            Kind::Circle { .. } => ObjectType::Circle,
            Kind::Line { .. } => ObjectType::Line,
            Kind::Text { .. } => ObjectType::Text,
            Kind::TextStyle => ObjectType::TextStyle,
            Kind::Tip(_) => ObjectType::Tip,
        }
    }

    /// What it is, for messages: "a circle".
    #[must_use]
    pub fn kind(&self) -> &'static str {
        self.object_type().kind()
    }

    /// The tip, if it is one.
    pub(crate) fn as_tip(&self) -> Option<Tip> {
        match self.kind {
            Kind::Tip(tip) => Some(tip),
            _ => None,
        }
    }

    /// Another object like it with `property` set, replacing an earlier
    /// value. The function that sets it declares which types have it.
    pub(crate) fn with(
        mut self,
        property: Property,
    ) -> Result<Self, Error> {
        // Its copy would be dropped: the author meant the one shown.
        if self.added.get().is_some() {
            return Err(Error::AlreadyAdded(self.kind()));
        }
        let which = discriminant(&property);
        self.properties.retain(|set| discriminant(set) != which);
        self.properties.push(property);
        self.added = Arc::default();
        Ok(self)
    }

    /// Another object like it with every property set on `style`.
    pub(crate) fn with_style(
        self,
        style: Self,
    ) -> Result<Self, Error> {
        style.properties.into_iter().try_fold(self, Self::with)
    }

    /// Its property `name` in `scene`, to follow and to animate.
    pub(crate) fn property(
        &self,
        name: &str,
        scene: &Scene,
    ) -> Result<(Expr, Animatable), Error> {
        let property = self.object_type().property(name)?;
        let object = self.kind();
        let not_added = || Error::NotAdded {
            object,
            property: name.into(),
        };
        let added = *self.added.get().ok_or_else(not_added)?;
        (property.read)(added, scene).ok_or_else(not_added)
    }

    /// Add it to `scene`.
    pub(crate) fn add_to(
        &self,
        scene: &mut Scene,
    ) -> Result<(), Error> {
        use Property as P;
        // Only properties the type has can be set, so each last arm is
        // never reached.
        if self.added.get().is_some() {
            return Err(Error::AlreadyAdded(self.kind()));
        }
        let properties = self.properties.iter().cloned();
        let added = match &self.kind {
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
            Kind::Scene | Kind::TextStyle | Kind::Tip(_) => {
                return Err(Error::NotDrawn(self.kind()));
            }
        };
        // Only this function sets it, holding the scene.
        self.added.get_or_init(|| added);
        Ok(())
    }
}

type Read = fn(Added, &Scene) -> Option<(Expr, Animatable)>;

/// Read a field of one kind of object, or, with no kind named, of any.
macro_rules! field {
    ($kind:ident.$field:ident) => {
        |added, scene| match added {
            Added::$kind(object) => {
                Some(read(object.$field(), scene))
            }
            _ => None,
        }
    };
    ($kind:ident.$field:ident, $x:ident, $y:ident) => {
        |added, scene| match added {
            Added::$kind(object) => Some(read_point(
                object.$field(),
                object.$x(),
                object.$y(),
                scene,
            )),
            _ => None,
        }
    };
    ($field:ident) => {
        |added, scene| {
            Some(match added {
                Added::Circle(object) => read(object.$field(), scene),
                Added::Line(object) => read(object.$field(), scene),
                Added::Text(object) => read(object.$field(), scene),
            })
        }
    };
}

/// A property of an object in the scene, which scripts can follow, and
/// animate with `to`.
pub struct ObjectProperty {
    name: &'static str,
    doc: &'static str,
    value_type: Type,
    read: Read,
}

impl fmt::Debug for ObjectProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectProperty")
            .field("name", &self.name)
            .field("value_type", &self.value_type)
            .finish_non_exhaustive()
    }
}

impl ObjectProperty {
    const fn new(
        name: &'static str,
        doc: &'static str,
        value_type: Type,
        read: Read,
    ) -> Self {
        Self {
            name,
            doc,
            value_type,
            read,
        }
    }
    /// The name scripts read it by.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// What it is, in a sentence or two.
    #[must_use]
    pub fn doc(&self) -> &'static str {
        self.doc
    }
    /// The type of its value.
    #[must_use]
    pub fn value_type(&self) -> Type {
        self.value_type
    }
}

/// What every object in the scene has.
static SHARED: [ObjectProperty; 6] = [
    ObjectProperty::new(
        "position",
        "Where the object is, with y up.",
        Type::Vector,
        |added, scene| {
            fn position<T: Node2d>(
                object: Handle<T>,
                scene: &Scene,
            ) -> (Expr, Animatable) {
                let x = object.position_x();
                let y = object.position_y();
                read_point(object.position(), x, y, scene)
            }
            Some(match added {
                Added::Circle(object) => position(object, scene),
                Added::Line(object) => position(object, scene),
                Added::Text(object) => position(object, scene),
            })
        },
    ),
    ObjectProperty::new(
        "scale",
        "How large the object is; 1 is its own size.",
        Type::Number,
        field!(scale),
    ),
    ObjectProperty::new(
        "rotation",
        "How far the object is turned, in radians counterclockwise.",
        Type::Number,
        field!(rotation),
    ),
    ObjectProperty::new(
        "opacity",
        "How visible the object is, from 0 to 1.",
        Type::Number,
        field!(opacity),
    ),
    ObjectProperty::new(
        "stroke_color",
        "The outline's colour.",
        Type::Color,
        field!(stroke_color),
    ),
    ObjectProperty::new(
        "stroke_width",
        "The outline's width.",
        Type::Number,
        field!(stroke_width),
    ),
];

static CIRCLE: [ObjectProperty; 2] = [
    ObjectProperty::new(
        "radius",
        "The distance from its centre to its edge.",
        Type::Number,
        field!(Circle.radius),
    ),
    ObjectProperty::new(
        "fill",
        "The colour inside.",
        Type::Color,
        field!(Circle.fill),
    ),
];

static LINE: [ObjectProperty; 4] = [
    ObjectProperty::new(
        "start",
        "Where the line starts, from its position.",
        Type::Vector,
        field!(Line.start, start_x, start_y),
    ),
    ObjectProperty::new(
        "end",
        "Where the line ends, from its position.",
        Type::Vector,
        field!(Line.end, end_x, end_y),
    ),
    ObjectProperty::new(
        "end_offset",
        "How far before its end the line stops.",
        Type::Number,
        field!(Line.end_offset),
    ),
    ObjectProperty::new(
        "reveal",
        "How much of the line is drawn, from 0 to 1.",
        Type::Number,
        field!(Line.reveal),
    ),
];

static TEXT: [ObjectProperty; 3] = [
    ObjectProperty::new(
        "content",
        "What it says. It changes at the end of an animation.",
        Type::Text,
        field!(Text.content),
    ),
    ObjectProperty::new(
        "font_size",
        "The text's size.",
        Type::Number,
        field!(Text.font_size),
    ),
    ObjectProperty::new(
        "fill",
        "The text's colour.",
        Type::Color,
        field!(Text.fill),
    ),
];

/// A type of [`Object`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ObjectType {
    /// The script's scene.
    Scene,
    /// A circle.
    Circle,
    /// A straight line.
    Line,
    /// A text that is drawn.
    Text,
    /// Settings for texts to share.
    TextStyle,
    /// What a line can have at its ends.
    Tip,
}

impl ObjectType {
    /// Every type of object.
    pub const ALL: [Self; 6] = [
        Self::Scene,
        Self::Circle,
        Self::Line,
        Self::Text,
        Self::TextStyle,
        Self::Tip,
    ];
    /// The types that can be added to a scene.
    pub(crate) const DRAWN: &[Self] =
        &[Self::Circle, Self::Line, Self::Text];

    /// The name of the type, as an editor shows it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Scene => "Scene",
            Self::Circle => "Circle",
            Self::Line => "Line",
            Self::Text => "TextObject",
            Self::TextStyle => "TextStyle",
            Self::Tip => "Tip",
        }
    }
    /// What it is, in a sentence, for an editor.
    #[must_use]
    pub fn doc(self) -> &'static str {
        match self {
            Self::Scene => "The scene, to add objects to.",
            Self::Circle => "A circle.",
            Self::Line => "A straight line.",
            Self::Text => "A text that is drawn.",
            Self::TextStyle => "Settings for texts to share.",
            Self::Tip => "What a line can have at its ends.",
        }
    }
    /// What it is, for messages: "a circle".
    pub(crate) fn kind(self) -> &'static str {
        match self {
            Self::Scene => "a scene",
            Self::Circle => "a circle",
            Self::Line => "a line",
            Self::Text => "a text object",
            Self::TextStyle => "a text style",
            Self::Tip => "a tip",
        }
    }
    /// What one can follow and animate once it is in the scene.
    pub fn properties(
        self,
    ) -> impl Iterator<Item = &'static ObjectProperty> {
        let own: &[ObjectProperty] = match self {
            Self::Circle => &CIRCLE,
            Self::Line => &LINE,
            Self::Text => &TEXT,
            Self::Scene | Self::TextStyle | Self::Tip => &[],
        };
        let shared: &[ObjectProperty] = if Self::DRAWN.contains(&self)
        {
            &SHARED
        } else {
            &[]
        };
        own.iter().chain(shared)
    }
    /// The property called `name`.
    fn property(
        self,
        name: &str,
    ) -> Result<&'static ObjectProperty, Error> {
        self.properties()
            .find(|property| property.name == name)
            .ok_or_else(|| Error::Property {
                object: self.kind(),
                property: name.into(),
            })
    }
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
