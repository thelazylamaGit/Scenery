//! [`Object`]: what to draw, kept as data until it is added to a scene.
use std::fmt;
use std::mem::discriminant;

use scenery_expr::Expr;
use scenery_motiongfx::canvas::{
    Circle, Line, Scene, Text, TextAlign, Tip,
};

use crate::Error;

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
}

/// One property, checked when it was set.
#[derive(Clone, Debug)]
pub(crate) enum Property {
    Position(Expr),
    Fill(Expr),
    Stroke { color: Expr, width: Expr },
    LineDash(Vec<f64>),
    StartTip(Tip),
    EndTip(Tip),
    EndOffset(Expr),
    FontSize(Expr),
    Align(TextAlign),
    TabularNumbers(Expr),
}

impl Property {
    /// The function that sets it.
    fn name(&self) -> &'static str {
        match self {
            Self::Position(_) => "position",
            Self::Fill(_) => "fill",
            Self::Stroke { .. } => "stroke",
            Self::LineDash(_) => "line_dash",
            Self::StartTip(_) => "start_tip",
            Self::EndTip(_) => "end_tip",
            Self::EndOffset(_) => "end_offset",
            Self::FontSize(_) => "font_size",
            Self::Align(_) => "align",
            Self::TabularNumbers(_) => "tabular_numbers",
        }
    }
}

impl Kind {
    fn has(&self, property: &Property) -> bool {
        use Property as P;
        match self {
            Self::Scene | Self::Tip(_) => false,
            Self::Circle { .. } => matches!(
                property,
                P::Position(_) | P::Fill(_) | P::Stroke { .. }
            ),
            Self::Line { .. } => matches!(
                property,
                P::Position(_)
                    | P::Stroke { .. }
                    | P::LineDash(_)
                    | P::StartTip(_)
                    | P::EndTip(_)
                    | P::EndOffset(_)
            ),
            Self::Text { .. } => {
                matches!(property, P::Position(_) | P::Stroke { .. })
                    || Self::TextStyle.has(property)
            }
            Self::TextStyle => matches!(
                property,
                P::Fill(_)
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
            Kind::Circle { .. } => "a circle",
            Kind::Line { .. } => "a line",
            Kind::Text { .. } => "a text object",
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
        if !self.kind.has(&property) {
            return Err(Error::Property {
                object: self.kind(),
                property: property.name(),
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

    /// Add it to `scene`.
    pub(crate) fn add_to(
        self,
        scene: &mut Scene,
    ) -> Result<(), Error> {
        use Property as P;
        // `with` let in only properties the kind has, so each last arm
        // is never reached.
        let name = self.kind();
        let properties = self.properties.into_iter();
        match self.kind {
            Kind::Circle { radius } => {
                scene.add(properties.fold(
                    Circle::new(radius),
                    |circle, property| match property {
                        P::Position(point) => circle.position(point),
                        P::Fill(color) => circle.fill(color),
                        P::Stroke { color, width } => {
                            circle.stroke(color, width)
                        }
                        _ => circle,
                    },
                ));
            }
            Kind::Line { start, end } => {
                scene.add(properties.fold(
                    Line::new(start, end),
                    |line, property| match property {
                        P::Position(point) => line.position(point),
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
                        _ => line,
                    },
                ));
            }
            Kind::Text { content } => {
                scene.add(properties.fold(
                    Text::new(content),
                    |text, property| match property {
                        P::Position(point) => text.position(point),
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
                ));
            }
            Kind::Scene | Kind::TextStyle | Kind::Tip(_) => {
                return Err(Error::NotDrawn(name));
            }
        }
        Ok(())
    }
}
