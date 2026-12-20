//! `box-shadow`: shadows as they are set, and as a node has them.

use std::ops::Deref;
use std::sync::Arc;

use peniko::Color;

use super::value::{
    ColorValue, Context, IntoValue, Length, Specified, Value,
    VarValue,
};

/// A shadow a box casts, as CSS's `box-shadow` writes one: the box's
/// shape moved, grown and blurred, outside the box or
/// [inside](Self::inset) it.
///
/// ```
/// use scenery_ui_style::{Shadow, Style, Styled, px, var};
///
/// // box-shadow: 0 1px 2px var(--edge), 0 8px 24px var(--lift)
/// let raised = Style::new().box_shadow([
///     Shadow::new(px(0.0), px(1.0)).blur(px(2.0)).color(var("edge")),
///     Shadow::new(px(0.0), px(8.0)).blur(px(24.0)).color(var("lift")),
/// ]);
/// ```
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct Shadow {
    /// How far it is moved to the right.
    pub x: Value<Length>,
    /// How far it is moved down.
    pub y: Value<Length>,
    /// How far its edge is softened over.
    pub blur: Value<Length>,
    /// How far it is grown on each side.
    pub spread: Value<Length>,
    /// Its colour.
    pub color: Value<ColorValue>,
    /// Whether it falls inside the box, over its background.
    pub inset: bool,
}

impl Shadow {
    /// A hard shadow in the node's text colour, moved `x` to the right
    /// and `y` down.
    pub fn new(
        x: impl IntoValue<Length>,
        y: impl IntoValue<Length>,
    ) -> Self {
        Self {
            x: x.into_value(),
            y: y.into_value(),
            blur: Value::Is(Length::Px(0.0)),
            spread: Value::Is(Length::Px(0.0)),
            color: Value::Is(ColorValue::Current),
            inset: false,
        }
    }

    /// This shadow with its edge softened over `blur`.
    pub fn blur(self, blur: impl IntoValue<Length>) -> Self {
        Self {
            blur: blur.into_value(),
            ..self
        }
    }

    /// This shadow grown by `spread` on each side.
    pub fn spread(self, spread: impl IntoValue<Length>) -> Self {
        Self {
            spread: spread.into_value(),
            ..self
        }
    }

    /// This shadow in `color`.
    pub fn color(self, color: impl IntoValue<ColorValue>) -> Self {
        Self {
            color: color.into_value(),
            ..self
        }
    }

    /// This shadow falling inside the box.
    pub fn inset(self) -> Self {
        Self {
            inset: true,
            ..self
        }
    }

    /// This as a node has it, unless a variable in it isn't set to what
    /// it must be.
    fn compute(&self, cx: &Context<'_>) -> Option<BoxShadow> {
        Some(BoxShadow {
            x: cx.part(&self.x)?.compute(cx),
            y: cx.part(&self.y)?.compute(cx),
            blur: cx.part(&self.blur)?.compute(cx).max(0.0),
            spread: cx.part(&self.spread)?.compute(cx),
            color: cx.part(&self.color)?.compute(cx),
            inset: self.inset,
        })
    }
}

/// The shadows a box casts, the first on top: what
/// [`box_shadow`](super::Styled::box_shadow) takes. Made from a
/// [`Shadow`], or an array or `Vec` of them; empty for CSS's `none`.
#[derive(Clone, Debug)]
pub struct Shadows(List);

#[derive(Clone, Debug)]
enum List {
    /// Known while compiling, so a stylesheet needs no setting up.
    Static(&'static [Shadow]),
    Shared(Arc<[Shadow]>),
}

impl Shadows {
    /// These shadows.
    #[must_use]
    pub const fn new(shadows: &'static [Shadow]) -> Self {
        Self(List::Static(shadows))
    }
}

impl Deref for Shadows {
    type Target = [Shadow];

    fn deref(&self) -> &[Shadow] {
        match &self.0 {
            List::Static(shadows) => shadows,
            List::Shared(shadows) => shadows,
        }
    }
}

impl PartialEq for Shadows {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl From<Shadow> for Shadows {
    fn from(shadow: Shadow) -> Self {
        Self(List::Shared([shadow].into()))
    }
}

impl From<Vec<Shadow>> for Shadows {
    fn from(shadows: Vec<Shadow>) -> Self {
        Self(List::Shared(shadows.into()))
    }
}

impl<const N: usize> From<[Shadow; N]> for Shadows {
    fn from(shadows: [Shadow; N]) -> Self {
        Self(List::Shared(shadows.into()))
    }
}

impl<const N: usize> IntoValue<Shadows> for [Shadow; N] {
    fn into_value(self) -> Value<Shadows> {
        Value::Is(self.into())
    }
}

impl Specified for Shadows {
    type Computed = Option<Arc<[BoxShadow]>>;

    /// As in CSS, one that can't be worked out leaves none.
    fn compute(&self, cx: &Context<'_>) -> Self::Computed {
        if self.is_empty() {
            return None;
        }
        self.iter().map(|shadow| shadow.compute(cx)).collect()
    }

    fn from_var(_: VarValue) -> Option<Self> {
        None
    }
}

/// A shadow a node's box casts, in logical pixels: a [`Shadow`] worked
/// out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    /// How far it is moved to the right.
    pub x: f64,
    /// How far it is moved down.
    pub y: f64,
    /// CSS's blur radius: twice the standard deviation it is blurred by.
    pub blur: f64,
    /// How far it is grown on each side.
    pub spread: f64,
    /// Its colour.
    pub color: Color,
    /// Whether it falls inside the box.
    pub inset: bool,
}
