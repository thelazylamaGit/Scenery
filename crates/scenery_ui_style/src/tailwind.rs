//! Short names for common settings of [`Styled`]'s properties.

use super::prop::{IntoProp, One};
use super::property::Styled;
use super::value::{
    ColorValue, FontVariantNumeric, Length, pct, rem,
};
use super::{
    Align, Display, FlexDirection, Justify, Overflow, Position,
    TextOverflow, WhiteSpace,
};

/// `steps` of Tailwind's spacing scale, a quarter of a `rem` (4 px) each.
fn step(steps: impl Into<f64>) -> Length {
    rem(steps.into() / 4.0)
}

/// Tailwind's names for common settings, each only setting the CSS
/// properties it says.
///
/// Spacing counts in Tailwind's steps of 4 px, and takes whole numbers or
/// fractions: `.px(2)` is 8 px, `.py(0.5)` is 2 px.
pub trait Tailwind: Styled {
    /// `display: flex`.
    fn flex(self) -> Self {
        self.display(Display::Flex)
    }

    /// `display: flex; flex-direction: column`.
    fn flex_col(self) -> Self {
        self.flex().flex_direction(FlexDirection::Column)
    }

    /// `flex: 1`: takes an equal share of the line, whatever its content.
    fn flex_1(self) -> Self {
        self.flex_grow(1.0).flex_shrink(1.0).flex_basis(pct(0.0))
    }

    /// `flex-grow: 1`.
    fn grow(self) -> Self {
        self.flex_grow(1.0)
    }

    /// `flex-shrink: 0`.
    fn shrink_0(self) -> Self {
        self.flex_shrink(0.0)
    }

    /// `align-items: center`.
    fn items_center(self) -> Self {
        self.align_items(Align::Center)
    }

    /// `justify-content: center`.
    fn justify_center(self) -> Self {
        self.justify_content(Justify::Center)
    }

    /// `justify-content: space-between`.
    fn justify_between(self) -> Self {
        self.justify_content(Justify::SpaceBetween)
    }

    /// `position: relative`.
    fn relative(self) -> Self {
        self.position(Position::Relative)
    }

    /// `position: absolute`.
    fn absolute(self) -> Self {
        self.position(Position::Absolute)
    }

    /// `position: fixed`.
    fn fixed(self) -> Self {
        self.position(Position::Fixed)
    }

    /// `padding`, in steps.
    fn p(self, steps: impl Into<f64>) -> Self {
        self.padding(step(steps))
    }

    /// `padding-left` and `padding-right`, in steps.
    fn px(self, steps: impl Into<f64>) -> Self {
        let length = step(steps);
        self.padding_left(length).padding_right(length)
    }

    /// `padding-top` and `padding-bottom`, in steps.
    fn py(self, steps: impl Into<f64>) -> Self {
        let length = step(steps);
        self.padding_top(length).padding_bottom(length)
    }

    /// `margin`, in steps.
    fn m(self, steps: impl Into<f64>) -> Self {
        self.margin(step(steps))
    }

    /// `margin-left` and `margin-right`, in steps.
    fn mx(self, steps: impl Into<f64>) -> Self {
        let length = step(steps);
        self.margin_left(length).margin_right(length)
    }

    /// `margin-top` and `margin-bottom`, in steps.
    fn my(self, steps: impl Into<f64>) -> Self {
        let length = step(steps);
        self.margin_top(length).margin_bottom(length)
    }

    /// `width` and `height`, in steps.
    fn size(self, steps: impl Into<f64>) -> Self {
        let length = step(steps);
        self.width(length).height(length)
    }

    /// `width: 100%`.
    fn w_full(self) -> Self {
        self.width(pct(100.0))
    }

    /// `height: 100%`.
    fn h_full(self) -> Self {
        self.height(pct(100.0))
    }

    /// `background-color`.
    fn bg<M>(
        self,
        color: impl IntoProp<Self, One<ColorValue>, M>,
    ) -> Self {
        self.background_color(color)
    }

    /// `border-radius` large enough for round ends.
    fn rounded_full(self) -> Self {
        self.border_radius(super::value::px(9999.0))
    }

    /// `font-variant-numeric: tabular-nums`.
    fn tabular_nums(self) -> Self {
        self.font_variant_numeric(FontVariantNumeric::TabularNums)
    }

    /// `white-space: nowrap`.
    fn nowrap(self) -> Self {
        self.white_space(WhiteSpace::NoWrap)
    }

    /// Text on one line, ending with an ellipsis if it doesn't fit:
    /// `overflow: hidden; text-overflow: ellipsis; white-space: nowrap`.
    fn truncate(self) -> Self {
        self.overflow(Overflow::Hidden)
            .text_overflow(TextOverflow::Ellipsis)
            .nowrap()
    }
}

impl<T: Styled> Tailwind for T {}
