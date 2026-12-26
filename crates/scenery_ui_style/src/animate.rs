//! Properties' values between two others: which have any, what they are,
//! and putting one in a style.

use std::sync::Arc;

use peniko::Color;

use super::gradient::BoxGradient;
use super::property::{Properties, Property};
use super::shadow::BoxShadow;
use super::translate::BoxTranslate;
use super::{BoxStyle, Dimension, Display, TextStyle, Visibility};

/// A property's computed value, of the types with others between them.
#[derive(Clone, Debug, PartialEq)]
pub enum AnimatedValue {
    /// A number, or a length in logical pixels.
    Number(f64),
    /// A length that may also be a percentage, or `auto`, which nothing
    /// is between.
    Dimension(Dimension),
    /// A colour.
    Color(Color),
    /// Shadows; `None` for none.
    Shadows(Option<Arc<[BoxShadow]>>),
    /// How far it is moved; `None` for not at all.
    Translate(Option<Arc<BoxTranslate>>),
    /// Whether it shows.
    Visibility(Visibility),
    /// How it lays out its children, or that it isn't there.
    Display(Display),
    /// Whether it is in the top layer.
    Overlay(bool),
}

impl AnimatedValue {
    /// The value `progress` of the way from this to `to`, or past either
    /// where `progress` is outside `0.0..=1.0`; `None` if nothing is
    /// between them, as between `auto` and a length.
    ///
    /// Colours blend as in CSS, with their opacity multiplied in, in
    /// sRGB. Visibility is [`Visible`](Visibility::Visible) all the way
    /// between the two, so what fades out shows until it is gone, and
    /// so is a display between [`None`](Display::None) and another,
    /// and being in the top layer. Two others change half of the way.
    #[must_use]
    pub fn blend(&self, to: &Self, progress: f64) -> Option<Self> {
        let number = |a: f64, b: f64| a + (b - a) * progress;
        Some(match (self, to) {
            (Self::Number(a), Self::Number(b)) => {
                Self::Number(number(*a, *b))
            }
            (Self::Dimension(a), Self::Dimension(b)) => {
                Self::Dimension(a.blend(b, progress)?)
            }
            (Self::Color(a), Self::Color(b)) => {
                Self::Color(blend_colors(*a, *b, progress))
            }
            (Self::Shadows(a), Self::Shadows(b)) => {
                let a = a.as_deref().unwrap_or_default();
                let b = b.as_deref().unwrap_or_default();
                Self::Shadows(blend_shadows(a, b, progress)?)
            }
            (Self::Translate(a), Self::Translate(b)) => {
                let a = a.as_deref().unwrap_or(&BoxTranslate::ZERO);
                let b = b.as_deref().unwrap_or(&BoxTranslate::ZERO);
                let between = a.blend(b, progress)?;
                Self::Translate(Some(Arc::new(between)))
            }
            (Self::Visibility(a), Self::Visibility(b)) => {
                Self::Visibility(if progress <= 0.0 {
                    *a
                } else if progress >= 1.0 || a == b {
                    *b
                } else {
                    Visibility::Visible
                })
            }
            (Self::Display(a), Self::Display(b)) => {
                Self::Display(match (*a, *b) {
                    (a, _) if progress <= 0.0 => a,
                    (_, b) if progress >= 1.0 => b,
                    (Display::None, shown)
                    | (shown, Display::None) => shown,
                    (a, _) if progress < 0.5 => a,
                    (_, b) => b,
                })
            }
            (Self::Overlay(a), Self::Overlay(b)) => {
                Self::Overlay(if progress <= 0.0 {
                    *a
                } else if progress >= 1.0 {
                    *b
                } else {
                    *a || *b
                })
            }
            _ => return None,
        })
    }
}

fn blend_colors(a: Color, b: Color, progress: f64) -> Color {
    // An easing may overshoot, and what a screen shows stops at its
    // limits.
    let in_range = |c: f32| c.clamp(0.0, 1.0);
    let mixed = a
        .premultiply()
        .lerp_rect(b.premultiply(), progress as f32)
        .un_premultiply();
    Color::new(mixed.components.map(in_range))
}

/// Each shadow of `a` blended with that of `b` in its place; where one
/// has fewer, from or to none.
fn blend_shadows(
    a: &[BoxShadow],
    b: &[BoxShadow],
    progress: f64,
) -> Option<Option<Arc<[BoxShadow]>>> {
    // No shadow, of the kind of the one it is beside.
    let none = |beside: &BoxShadow| BoxShadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 0.0,
        color: Color::TRANSPARENT,
        inset: beside.inset,
    };
    let number = |a: f64, b: f64| a + (b - a) * progress;
    let pair = |at: usize| match (a.get(at), b.get(at)) {
        (Some(a), Some(b)) => (*a, *b),
        (Some(a), None) => (*a, none(a)),
        (None, Some(b)) => (none(b), *b),
        (None, None) => unreachable!("one is as long as this"),
    };
    let count = a.len().max(b.len());
    if (0..count).map(pair).any(|(a, b)| a.inset != b.inset) {
        return None;
    }
    let shadows = (0..count).map(pair).map(|(a, b)| BoxShadow {
        x: number(a.x, b.x),
        y: number(a.y, b.y),
        blur: number(a.blur, b.blur).max(0.0),
        spread: number(a.spread, b.spread),
        color: blend_colors(a.color, b.color, progress),
        inset: a.inset,
    });
    Some((count > 0).then(|| shadows.collect()))
}

/// A computed value's place in a style: how it is read and written as an
/// [`AnimatedValue`], if its type is one of those.
pub(super) trait Field {
    /// Whether values of its type have others between them.
    const BLENDS: bool = false;

    fn get(&self) -> Option<AnimatedValue> {
        None
    }

    fn set(&mut self, _: AnimatedValue) {}
}

/// Types with nothing between their values.
macro_rules! discrete {
    ($($ty:ty),+ $(,)?) => {
        $(impl Field for $ty {})+
    };
}

discrete!(
    super::Display,
    super::Position,
    super::FlexDirection,
    super::FlexWrap,
    super::Overflow,
    super::BackgroundClip,
    super::TextOverflow,
    super::TextBoxTrim,
    super::TextBoxEdge,
    super::ScrollbarWidth,
    super::TextAlign,
    super::WhiteSpace,
    super::FontFamily,
    Option<super::Align>,
    Option<f64>,
    Option<super::Justify>,
    Option<Arc<[BoxGradient]>>,
    Option<i32>,
    bool,
);

/// Types that are one of an [`AnimatedValue`]'s.
macro_rules! animated {
    ($($ty:ty: $variant:ident),+ $(,)?) => {$(
        impl Field for $ty {
            const BLENDS: bool = true;

            fn get(&self) -> Option<AnimatedValue> {
                Some(AnimatedValue::$variant(self.clone()))
            }

            fn set(&mut self, value: AnimatedValue) {
                if let AnimatedValue::$variant(value) = value {
                    *self = value;
                }
            }
        }
    )+};
}

animated!(
    f64: Number,
    Dimension: Dimension,
    Color: Color,
    Option<Arc<[BoxShadow]>>: Shadows,
    Option<Arc<BoxTranslate>>: Translate,
);

impl Field for Option<Color> {
    const BLENDS: bool = true;

    fn get(&self) -> Option<AnimatedValue> {
        self.map(AnimatedValue::Color)
    }

    fn set(&mut self, value: AnimatedValue) {
        if let AnimatedValue::Color(color) = value {
            *self = Some(color);
        }
    }
}

impl Property {
    /// Its value in a node's styles; `None` if it has nothing between
    /// its values.
    #[must_use]
    pub fn value(
        self,
        boxed: &BoxStyle,
        text: &TextStyle,
    ) -> Option<AnimatedValue> {
        self.get(boxed, text).or_else(|| {
            match self {
                Self::BackgroundColor => Some(Color::TRANSPARENT),
                // What it would have, were there a line to draw.
                Self::BorderTopColor
                | Self::BorderRightColor
                | Self::BorderBottomColor
                | Self::BorderLeftColor
                | Self::OutlineColor => Some(text.color),
                // The others switch, and scrollbars nobody styled have
                // colours only the UI knows.
                _ => None,
            }
            .map(AnimatedValue::Color)
        })
    }

    /// Whether its value differs between a node's styles, each as
    /// [`value`](Self::value) takes them.
    #[must_use]
    pub fn differs(
        self,
        (boxed, text): (&BoxStyle, &TextStyle),
        (other_boxed, other_text): (&BoxStyle, &TextStyle),
    ) -> bool {
        // Alike as they are kept, before what stands in for none.
        self.get(boxed, text) != self.get(other_boxed, other_text)
    }

    /// Puts `value` in a node's text style, if it is a property of
    /// [that](Self::is_text).
    pub fn write_text(
        self,
        value: AnimatedValue,
        text: &mut TextStyle,
    ) {
        self.set_text(self.limit(value), text);
    }

    /// Puts `value` in the box style of a node whose text is `color`, if
    /// it is a property of that.
    pub fn write_box(
        self,
        value: AnimatedValue,
        boxed: &mut BoxStyle,
        color: Color,
    ) {
        self.set_box(self.limit(value), boxed);
        // A line with a width and no colour of its own has the text's,
        // on its way to or from none too.
        match self {
            Self::BorderTopWidth
            | Self::BorderRightWidth
            | Self::BorderBottomWidth
            | Self::BorderLeftWidth => boxed.color_border(|| color),
            Self::OutlineWidth if boxed.has_outline() => {
                boxed.outline_color.get_or_insert(color);
            }
            _ => {}
        }
    }

    /// `value` kept to what the property takes, which an easing that
    /// overshoots goes past.
    pub(super) fn limit(self, value: AnimatedValue) -> AnimatedValue {
        let (low, high) = self.limits();
        match value {
            AnimatedValue::Number(v) => {
                AnimatedValue::Number(v.clamp(low, high))
            }
            AnimatedValue::Dimension(v) => {
                AnimatedValue::Dimension(match v {
                    // Layout keeps a calculated size from being
                    // negative, once it knows it.
                    Dimension::Auto
                    | Dimension::Calc(_)
                    | Dimension::Content(_) => v,
                    Dimension::Px(v) => {
                        Dimension::Px(v.clamp(low, high))
                    }
                    Dimension::Percent(v) => {
                        Dimension::Percent(v.clamp(low, high))
                    }
                })
            }
            value => value,
        }
    }

    /// The least and most its value may be.
    fn limits(self) -> (f64, f64) {
        match self {
            Self::Opacity => (0.0, 1.0),
            Self::FontWeight => (1.0, 1000.0),
            Self::Top
            | Self::Right
            | Self::Bottom
            | Self::Left
            | Self::MarginTop
            | Self::MarginRight
            | Self::MarginBottom
            | Self::MarginLeft
            | Self::LetterSpacing
            | Self::OutlineOffset => {
                (f64::NEG_INFINITY, f64::INFINITY)
            }
            _ => (0.0, f64::INFINITY),
        }
    }
}

impl Properties {
    /// Each of them that has values between others.
    pub fn blending(self) -> impl Iterator<Item = Property> {
        (self & Self::BLENDING).iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blend(
        a: AnimatedValue,
        b: AnimatedValue,
        progress: f64,
    ) -> Option<AnimatedValue> {
        a.blend(&b, progress)
    }

    #[test]
    fn lengths_blend_with_their_own_kind() {
        use AnimatedValue::Dimension as D;
        use Dimension::{Auto, Percent, Px};
        for (a, b, expected) in [
            (Px(10.0), Px(20.0), Some(Px(12.5))),
            (Percent(0.0), Percent(1.0), Some(Percent(0.25))),
            (Px(0.0), Percent(1.0), Some(Percent(0.25))),
            (Percent(1.0), Px(0.0), Some(Percent(0.75))),
            (Auto, Px(1.0), None),
            (Auto, Auto, None),
        ] {
            assert_eq!(blend(D(a), D(b), 0.25), expected.map(D));
        }
    }

    #[test]
    fn a_length_and_a_percentage_have_a_calculation_between() {
        use AnimatedValue::Dimension as D;
        use Dimension::{Percent, Px};
        let between = |a, b, progress| {
            let Some(D(value)) = blend(D(a), D(b), progress) else {
                panic!("there is something between them");
            };
            value
        };
        let quarter = between(Px(20.0), Percent(1.0), 0.25);
        assert_eq!(quarter.at(200.0), Some(65.0));
        // From there on, as when one is turned round on its way.
        let next = between(quarter, Px(5.0), 0.5);
        assert_eq!(next.at(200.0), Some(35.0));
    }

    #[test]
    fn colours_blend_with_their_opacity_multiplied_in() {
        let color = |a: Color, b: Color, progress| {
            let value = blend(
                AnimatedValue::Color(a),
                AnimatedValue::Color(b),
                progress,
            );
            let Some(AnimatedValue::Color(color)) = value else {
                panic!("a colour");
            };
            color.to_rgba8().to_u8_array()
        };
        let red = Color::from_rgb8(255, 0, 0);
        let blue = Color::from_rgb8(0, 0, 255);
        assert_eq!(color(red, blue, 0.5), [128, 0, 128, 255]);
        // Nothing isn't black: what shows stays red as it fades.
        assert_eq!(
            color(Color::TRANSPARENT, red, 0.5),
            [255, 0, 0, 128]
        );
        assert_eq!(color(red, blue, 1.5), [0, 0, 255, 255]);
    }

    #[test]
    fn visibility_shows_until_a_fade_ends() {
        use AnimatedValue::Visibility as V;
        use Visibility::{Hidden, Visible};
        for (a, b, progress, expected) in [
            (Visible, Hidden, 0.0, Visible),
            (Visible, Hidden, 0.9, Visible),
            (Visible, Hidden, 1.0, Hidden),
            (Hidden, Visible, 0.0, Hidden),
            (Hidden, Visible, 0.1, Visible),
            // An easing that overshoots is at the nearer end.
            (Hidden, Visible, -0.1, Hidden),
            (Visible, Hidden, 1.1, Hidden),
            (Hidden, Hidden, 0.5, Hidden),
        ] {
            assert_eq!(
                blend(V(a), V(b), progress),
                Some(V(expected)),
                "{progress} from {a:?} to {b:?}"
            );
        }
    }

    #[test]
    fn a_display_is_there_until_its_end() {
        use AnimatedValue::Display as D;
        use Display::{Block, Flex, None};
        for (a, b, progress, expected) in [
            (Block, None, 0.0, Block),
            (Block, None, 0.9, Block),
            (Block, None, 1.0, None),
            (None, Flex, 0.0, None),
            (None, Flex, 0.1, Flex),
            (Block, Flex, 0.4, Block),
            (Block, Flex, 0.5, Flex),
        ] {
            assert_eq!(
                blend(D(a), D(b), progress),
                Some(D(expected)),
                "{progress} from {a:?} to {b:?}"
            );
        }
    }

    #[test]
    fn what_is_in_the_top_layer_is_until_its_end() {
        use AnimatedValue::Overlay as O;
        for (a, b, progress, expected) in [
            (true, false, 0.9, true),
            (true, false, 1.0, false),
            (false, true, 0.0, false),
            (false, true, 0.1, true),
        ] {
            assert_eq!(
                blend(O(a), O(b), progress),
                Some(O(expected))
            );
        }
    }

    #[test]
    fn shadows_blend_in_order_and_from_none() {
        let shadow = |y, inset| BoxShadow {
            x: 0.0,
            y,
            blur: 2.0 * y,
            spread: 0.0,
            color: Color::BLACK,
            inset,
        };
        let list = |shadows: &[BoxShadow]| {
            AnimatedValue::Shadows(
                (!shadows.is_empty()).then(|| shadows.into()),
            )
        };
        let half = BoxShadow {
            color: Color::BLACK.with_alpha(0.5),
            ..shadow(4.0, false)
        };
        assert_eq!(
            blend(
                list(&[shadow(2.0, true)]),
                list(&[shadow(4.0, true), shadow(8.0, false)]),
                0.5
            ),
            Some(list(&[shadow(3.0, true), half]))
        );
        assert_eq!(
            blend(
                list(&[shadow(2.0, true)]),
                list(&[shadow(2.0, false)]),
                0.5
            ),
            None,
            "nothing is between inside and outside"
        );
        assert_eq!(blend(list(&[]), list(&[]), 0.5), Some(list(&[])));
    }

    #[test]
    fn only_some_properties_blend() {
        let all: Vec<_> = Properties::ALL.blending().collect();
        for property in [
            Property::BackgroundColor,
            Property::Color,
            Property::Opacity,
            Property::BoxShadow,
            Property::Width,
            Property::MarginLeft,
            Property::PaddingTop,
            Property::BorderTopLeftRadius,
            Property::FontSize,
        ] {
            assert!(all.contains(&property), "{property:?}");
        }
        for property in [
            Property::BackgroundImage,
            Property::Display,
            Property::ZIndex,
            Property::Visibility,
            Property::Cursor,
            Property::FontFamily,
            Property::AlignItems,
            Property::TransitionDuration,
        ] {
            assert!(!all.contains(&property), "{property:?}");
        }
    }

    #[test]
    fn what_is_written_is_what_the_property_takes() {
        let mut boxed = BoxStyle::INITIAL;
        let mut text = TextStyle::default();
        let mut write = |property: Property, value| {
            let value = AnimatedValue::Number(value);
            if property.is_text() {
                property.write_text(value, &mut text);
            } else {
                property.write_box(value, &mut boxed, Color::BLACK);
            }
        };
        write(Property::Opacity, 1.2);
        write(Property::PaddingLeft, -3.0);
        write(Property::OutlineOffset, -3.0);
        write(Property::OutlineWidth, 1.0);
        write(Property::LetterSpacing, 2.0);
        assert_eq!(boxed.opacity, 1.0);
        assert_eq!(boxed.padding.left, 0.0);
        assert_eq!(boxed.outline_offset, -3.0);
        assert_eq!(boxed.outline_color, Some(Color::BLACK));
        assert_eq!(text.letter_spacing, 2.0);
    }
}
