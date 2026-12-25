//! `translate`: how far a box is moved from where it was laid out, as it is
//! set, and as a node has it.

use std::sync::Arc;

use kurbo::{Size, Vec2};

use super::Dimension;
use super::calc::Calc;
use super::value::{
    Context, Extent, IntoValue, Keyword, Length, Specified, Value,
    Var, VarValue,
};

/// How far a box is moved from where it was laid out, with all in it:
/// what [`translate`](super::Styled::translate) takes.
///
/// Made from a length for the way right, or from a pair for the ways right
/// and down. A percentage is of the box's own size, so half of it back
/// centres a box on the point it was put at:
///
/// ```
/// use scenery_ui_style::{Style, Styled, pct, px};
///
/// // left: 50%; translate: -50% 4px
/// let centred = Style::new()
///     .left(pct(50.0))
///     .translate((pct(-50.0), px(4.0)));
/// ```
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct Translate(
    /// The ways right and down; `None` for CSS's `none`.
    pub(crate) Option<[Value<Extent>; 2]>,
);

impl Translate {
    /// Where it was laid out: CSS's `none`.
    pub const NONE: Self = Self(None);

    /// Moved `right` and `down`, which have to be lengths or percentages:
    /// it isn't moved at all if either is `auto` or a size.
    pub const fn new(
        right: Value<Extent>,
        down: Value<Extent>,
    ) -> Self {
        Self(Some([right, down]))
    }
}

/// What a box is moved by, worked out but for percentages of its size.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxTranslate {
    /// How far to the right.
    pub x: Dimension,
    /// How far down.
    pub y: Dimension,
}

impl BoxTranslate {
    /// Not at all, which moving to and from `none` goes by.
    pub(crate) const ZERO: Self = Self {
        x: Dimension::Px(0.0),
        y: Dimension::Px(0.0),
    };

    /// How far it moves a box of `size`, in logical pixels.
    #[doc(hidden)]
    #[must_use]
    pub fn of(&self, size: Size) -> Vec2 {
        Vec2::new(
            self.x.at(size.width).unwrap_or(0.0),
            self.y.at(size.height).unwrap_or(0.0),
        )
    }

    pub(crate) fn blend(
        &self,
        to: &Self,
        progress: f64,
    ) -> Option<Self> {
        Some(Self {
            x: self.x.blend(&to.x, progress)?,
            y: self.y.blend(&to.y, progress)?,
        })
    }
}

impl Specified for Translate {
    type Computed = Option<Arc<BoxTranslate>>;

    /// As in CSS, one that can't be worked out moves nothing.
    fn compute(&self, cx: &Context<'_>) -> Self::Computed {
        let [x, y] = self.0.as_ref()?;
        let part = |value| {
            cx.part(value).filter(|part| {
                !matches!(
                    part,
                    Dimension::Auto | Dimension::Content(_)
                )
            })
        };
        let (x, y) = (part(x)?, part(y)?);
        Some(Arc::new(BoxTranslate { x, y }))
    }

    fn from_var(_: &VarValue) -> Option<Self> {
        None
    }
}

impl<X, Y> IntoValue<Translate> for (X, Y)
where
    X: IntoValue<Extent>,
    Y: IntoValue<Extent>,
{
    fn into_value(self) -> Value<Translate> {
        let (x, y) = self;
        Value::Is(Translate::new(x.into_value(), y.into_value()))
    }
}

/// Lets it be set to a value alone, which is the way right.
macro_rules! alone {
    ($($ty:ty),+ $(,)?) => {$(
        impl IntoValue<Translate> for $ty {
            fn into_value(self) -> Value<Translate> {
                (self, Length::Px(0.0)).into_value()
            }
        }
    )+};
}

alone!(Length, Extent, Calc, Var);

impl IntoValue<Translate> for Translate {
    fn into_value(self) -> Value<Translate> {
        Value::Is(self)
    }
}

impl IntoValue<Translate> for Keyword {
    fn into_value(self) -> Value<Translate> {
        Value::Keyword(self)
    }
}
