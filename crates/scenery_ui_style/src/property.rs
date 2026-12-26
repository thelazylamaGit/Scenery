//! The table of properties, and [`Style`]: the declarations a node is
//! styled with.

use std::fmt;
use std::mem;
use std::ops::{BitAnd, BitOr};

use super::anchor::{
    AnchorNames, AnchorScope, Anchoring, InterestDelay,
    PositionAnchor, PositionArea, PositionTries, PositionTryOrder,
    PositionVisibility, work_out,
};
use super::animate::{AnimatedValue, Field};
#[cfg(feature = "devtools")]
use super::describe::{Describe, described};
use super::gradient::Gradients;
#[cfg(feature = "parse")]
use super::parse::{Css, Failure, signed};
use super::prop::{
    BackgroundParts, CustomProperty, IntoProp, One, Sides,
};
use super::resolve::{Inherits, Picked, Resolving};
use super::shadow::Shadows;
use super::sheet::State;
use super::transition::{
    Easing, List, Time, Transition, TransitionBehavior,
};
use super::translate::Translate;
use super::uses::Uses;
use super::value::{
    ColorValue, Extent, FontFamily, FontStyle, FontVariantNumeric,
    Length, Value, Var, VarValue, ZIndex,
};
use super::{
    Align, BackgroundClip, BoxStyle, Cursor, Display, FlexDirection,
    FlexWrap, Justify, Overflow, PointerEvents, Position, Presence,
    ScrollbarWidth, TextAlign, TextBoxEdge, TextBoxTrim,
    TextOverflow, TextStyle, UserSelect, Visibility, WhiteSpace,
};

/// Writes one property's value where it goes: into the box style, or a
/// copy of the parent's text style made once a property needs it.
macro_rules! assign {
    // Kept until all are known, as they only mean something together.
    (transition, $to:ident, $value:ident, $($path:ident).+) => {{
        $to.transition.$($path).+ = Some($value);
    }};
    // Of the few nodes that are anchors or placed by one.
    (anchoring, $to:ident, $value:ident, $($path:ident).+) => {{
        let value = match $to.pick($value, Inherits::No) {
            Picked::Is(value) => value,
            Picked::Inherit => {
                $to.cx.uses.add(Uses::BOX);
                $to.parent_box.anchoring().$($path).+.clone()
            }
            Picked::Initial => Anchoring::INITIAL.$($path).+,
        };
        $to.boxed.anchoring_mut().$($path).+ = value;
    }};
    (tries, $to:ident, $value:ident, $($path:ident).+) => {
        work_out($value, $to)
    };
    (boxed, $to:ident, $value:ident, $($path:ident).+) => {{
        let value = match $to.pick($value, Inherits::No) {
            Picked::Is(value) => value.into(),
            Picked::Inherit => {
                $to.cx.uses.add(Uses::BOX);
                $to.parent_box.$($path).+.clone()
            }
            Picked::Initial => BoxStyle::INITIAL.$($path).+,
        };
        $to.boxed.$($path).+ = value;
    }};
    (presence, $to:ident, $value:ident, $($path:ident).+) => {{
        let value = match $to.pick($value, Inherits::Yes) {
            Picked::Is(value) => value.into(),
            Picked::Inherit => $to.parent_presence.$($path).+,
            Picked::Initial => Presence::default().$($path).+,
        };
        $to.cx.uses.add(Uses::PRESENCE);
        $to.presence.$($path).+ = value;
    }};
    (text, $to:ident, $value:ident, $($path:ident).+) => {{
        let value = match $to.pick($value, Inherits::Yes) {
            Picked::Is(value) => value.into(),
            Picked::Inherit => $to.parent_text.$($path).+.clone(),
            Picked::Initial => TextStyle::default().$($path).+,
        };
        $to.text_mut().$($path).+ = value;
    }};
}

/// Reads or writes one property's computed value where it is kept, or
/// says whether there is anything between its values.
macro_rules! field {
    (get boxed, $boxed:ident, $text:ident, $($path:ident).+) => {
        Field::get(&$boxed.$($path).+)
    };
    (get text, $boxed:ident, $text:ident, $($path:ident).+) => {
        Field::get(&$text.$($path).+)
    };
    (get $group:ident, $($rest:tt)+) => { None };
    (set boxed boxed, $to:ident, $value:ident, $($path:ident).+) => {
        Field::set(&mut $to.$($path).+, $value)
    };
    (set text text, $to:ident, $value:ident, $($path:ident).+) => {
        Field::set(&mut $to.$($path).+, $value)
    };
    (set $of:ident $group:ident, $($rest:tt)+) => {{}};
    (copy boxed, $from:ident, $to:ident, $($path:ident).+) => {
        $to.$($path).+ = $from.$($path).+.clone()
    };
    (copy anchoring, $from:ident, $to:ident, $($path:ident).+) => {
        $to.anchoring_mut().$($path).+ =
            $from.anchoring().$($path).+.clone()
    };
    (copy $group:ident, $($rest:tt)+) => {{}};
    (is_text text) => { true };
    (is_text $group:ident) => { false };
    (inherits text) => { true };
    (inherits presence) => { true };
    (inherits $group:ident) => { false };
    (blends boxed, $($path:ident).+) => {
        blends(|style: &BoxStyle| &style.$($path).+)
    };
    (blends text, $($path:ident).+) => {
        blends(|style: &TextStyle| &style.$($path).+)
    };
    (blends $group:ident, $($path:ident).+) => { false };
}

/// Writes one property's computed value as CSS writes it, from where it is
/// kept.
#[cfg(feature = "devtools")]
macro_rules! computed {
    (transition, $boxed:ident, $($rest:tt)+) => { &$boxed.transition };
    (anchoring, $boxed:ident, $text:ident, $presence:ident,
        $($path:ident).+) => { &$boxed.anchoring().$($path).+ };
    (tries, $boxed:ident, $($rest:tt)+) => {
        &$boxed.anchoring().fallbacks
    };
    (boxed, $boxed:ident, $text:ident, $presence:ident, $($path:ident).+)
        => { &$boxed.$($path).+ };
    (text, $boxed:ident, $text:ident, $presence:ident, $($path:ident).+)
        => { &$text.$($path).+ };
    (presence, $boxed:ident, $text:ident, $presence:ident,
        $($path:ident).+) => { &$presence.$($path).+ };
}

/// Whether there is anything between values of the type of the field
/// that `field` reads.
const fn blends<S, F: Field>(field: fn(&S) -> &F) -> bool {
    let _ = field;
    F::BLENDS
}

/// Declares every property once: its method and CSS name, its type, and
/// where its computed value goes. `text` and `presence` properties
/// inherit; `boxed` ones don't, nor do `anchoring` and `tries`, of how a
/// box is placed by another, nor `transition`, whose are worked out
/// together.
macro_rules! properties {
    ($(
        $(#[$doc:meta])*
        $method:ident $variant:ident: $ty:ty
            => $group:ident $($path:ident).+;
    )+) => {
        /// A property set to a value.
        #[doc(hidden)]
        #[derive(Clone, Debug, PartialEq)]
        pub enum Declaration {
            $($variant(Value<$ty>),)+
            /// A custom property.
            Var(Var, VarValue),
        }

        /// One of CSS's properties, by its name: what a
        /// [`Transition`](crate::Transition) moves.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Property {
            $($(#[$doc])* $variant,)+
            /// Whether an open popover or dialog is in the top layer. Only
            /// opening and closing it sets this, but a transition can name
            /// it, to keep one that closes there until the transition ends.
            Overlay,
        }

        impl Property {
            const ALL: &'static [Self] =
                &[$(Self::$variant,)+ Self::Overlay];

            /// Its value as it is kept, if it has others between.
            pub(super) fn get(
                self,
                boxed: &BoxStyle,
                text: &TextStyle,
            ) -> Option<AnimatedValue> {
                match self {
                    $(Self::$variant => {
                        field!(get $group, boxed, text, $($path).+)
                    })+
                    Self::Overlay => None,
                }
            }

            /// Whether it is of a node's text style, which those in it
            /// inherit, rather than of its box.
            #[must_use]
            pub const fn is_text(self) -> bool {
                match self {
                    $(Self::$variant => field!(is_text $group),)+
                    Self::Overlay => false,
                }
            }

            /// Keeps `value` as its value, if it is of the box.
            pub(super) fn set_box(
                self,
                value: AnimatedValue,
                to: &mut BoxStyle,
            ) {
                match self {
                    $(Self::$variant => {
                        field!(set boxed $group, to, value, $($path).+);
                    })+
                    Self::Overlay => {}
                }
            }

            /// Has it be in `to` what it is in `from`, if it is of the
            /// box.
            pub(super) fn copy_box(
                self,
                from: &BoxStyle,
                to: &mut BoxStyle,
            ) {
                match self {
                    $(Self::$variant => {
                        field!(copy $group, from, to, $($path).+);
                    })+
                    Self::Overlay => {}
                }
            }

            /// Keeps `value` as its value, if it is of the text.
            pub(super) fn set_text(
                self,
                value: AnimatedValue,
                to: &mut TextStyle,
            ) {
                match self {
                    $(Self::$variant => {
                        field!(set text $group, to, value, $($path).+);
                    })+
                    Self::Overlay => {}
                }
            }
        }

        /// What developer tools show.
        #[cfg(feature = "devtools")]
        #[doc(hidden)]
        impl Property {
            /// Its name in CSS.
            #[must_use]
            pub fn name(self) -> String {
                match self {
                    $(Self::$variant => stringify!($method),)+
                    Self::Overlay => "overlay",
                }
                .replace('_', "-")
            }

            /// Whether a node that doesn't set it has its parent's.
            #[must_use]
            pub const fn inherits(self) -> bool {
                match self {
                    $(Self::$variant => field!(inherits $group),)+
                    Self::Overlay => false,
                }
            }

            /// Its value in a node with these styles, as CSS writes it;
            /// nothing for [`Overlay`](Self::Overlay), which no style has.
            #[must_use]
            pub fn computed_css(
                self,
                boxed: &BoxStyle,
                text: &TextStyle,
                presence: &Presence,
            ) -> String {
                let mut out = String::new();
                match self {
                    $(Self::$variant => computed!(
                        $group, boxed, text, presence, $($path).+
                    )
                    .describe_computed(self, &mut out),)+
                    Self::Overlay => {}
                }
                out
            }
        }

        #[cfg(feature = "devtools")]
        impl Declaration {
            /// The property it sets; `None` for a custom one.
            #[must_use]
            pub fn sets(&self) -> Option<Property> {
                self.property()?.iter().next()
            }

            /// What it sets it to, as CSS writes it.
            #[must_use]
            pub fn value_css(&self) -> String {
                match self {
                    $(Self::$variant(value) => described(value),)+
                    Self::Var(_, value) => described(value),
                }
            }
        }

        impl Properties {
            /// Every property.
            pub const ALL: Self =
                Self((1 << Property::ALL.len()) - 1);

            /// Those with values between others.
            pub(super) const BLENDING: Self = Self(
                0 $(| (field!(blends $group, $($path).+) as u128)
                    << Property::$variant as u32)+
            );
        }

        impl Declaration {
            /// The property it sets, alone in a set; `None` for a
            /// custom one.
            fn property(&self) -> Option<Properties> {
                match self {
                    $(Self::$variant(_) => {
                        Some(Properties(1 << Property::$variant as u32))
                    })+
                    Self::Var(..) => None,
                }
            }

            pub(super) fn apply<'a>(
                &'a self,
                to: &mut Resolving<'a>,
            ) {
                match self {
                    $(Self::$variant(value) => {
                        assign!($group, to, value, $($path).+);
                    })+
                    Self::Var(..) => {}
                }
                if to.cx.calculated.take()
                    && let Some(set) = self.property()
                    && let Some(property) = set.iter().next()
                {
                    to.keep_in_range(property);
                }
            }
        }

        #[cfg(feature = "parse")]
        impl Declaration {
            /// The name of its variant, for the Rust a macro writes.
            pub(crate) fn variant(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => stringify!($variant),)+
                    Self::Var(..) => "Var",
                }
            }

            /// Writes the Rust that makes its value.
            pub(crate) fn write_value(&self, out: &mut String) {
                match self {
                    $(Self::$variant(value) => value.write(out),)+
                    Self::Var(_, value) => value.write(out),
                }
            }
        }

        /// The property CSS calls `name`, if the table has it.
        #[cfg(feature = "parse")]
        pub(crate) fn property(name: &str) -> Option<Property> {
            $(if is_method(name, stringify!($method)) {
                return Some(Property::$variant);
            })+
            None
        }

        /// Reads the value of the property CSS calls `name`, which the
        /// table must have.
        #[cfg(feature = "parse")]
        pub(crate) fn parse_property<'i>(
            name: &str,
            input: &mut cssparser::Parser<'i, '_>,
        ) -> Result<Declaration, Failure<'i>> {
            $(if is_method(name, stringify!($method)) {
                let value = signed::<Value<$ty>>(name, input);
                return value.map(Declaration::$variant);
            })+
            unreachable!("`{name}` is checked before its value is read")
        }

        /// Anything with a [`Style`]: the style itself, and every node.
        ///
        /// A type of your own gets this from [`AsNode`].
        ///
        /// Each method sets the CSS property of the same name. Setting
        /// one again replaces it.
        ///
        /// On a node, with the `reactive` feature, each also takes a
        /// closure that returns such a value. It is called again when a
        /// signal it read changes, and only that property is worked out
        /// again: see [`IntoProp`].
        pub trait Styled: Sized {
            /// What the methods change: a [`Style`], or what every
            /// builder of a node is made on.
            type Base: StyleBase;

            /// What the methods change.
            fn base_mut(&mut self) -> &mut Self::Base;

            $(
                $(#[$doc])*
                fn $method<M>(
                    mut self,
                    value: impl IntoProp<Self, One<$ty>, M>,
                ) -> Self {
                    value.set(
                        &mut self,
                        One(&[Declaration::$variant]),
                    );
                    self
                }
            )+

            /// Sets the custom property `var` on this node and all in
            /// it: CSS's `--name: value`.
            fn set_var<M>(
                mut self,
                var: Var,
                value: impl IntoProp<Self, CustomProperty, M>,
            ) -> Self {
                value.set(&mut self, CustomProperty(var));
                self
            }

            /// Sets whether content outside it is drawn, or scrolled,
            /// along both axes: CSS's `overflow`.
            fn overflow<M>(
                mut self,
                value: impl IntoProp<Self, One<Overflow>, M>,
            ) -> Self {
                let axes = &[Declaration::OverflowX, Declaration::OverflowY];
                value.set(&mut self, One(axes));
                self
            }

            /// Sets which space above and below its text is left out, and
            /// what to trim to: CSS's `text-box`.
            /// `text_box(TextBoxTrim::TrimBoth, TextBoxEdge::CapAlphabetic)`
            /// has capitals and digits centred where the box is.
            fn text_box<T, U>(
                self,
                trim: impl IntoProp<Self, One<TextBoxTrim>, T>,
                edge: impl IntoProp<Self, One<TextBoxEdge>, U>,
            ) -> Self {
                self.text_box_trim(trim).text_box_edge(edge)
            }

            /// Sets the colours of its scrollbars, and those of all in
            /// it: their thumbs, which move, and the tracks they move
            /// along. CSS's `scrollbar-color`.
            fn scrollbar_color<T, U>(
                self,
                thumb: impl IntoProp<Self, One<ColorValue>, T>,
                track: impl IntoProp<Self, One<ColorValue>, U>,
            ) -> Self {
                self.scrollbar_thumb_color(thumb)
                    .scrollbar_track_color(track)
            }

            /// Has some of its properties move to a new value rather than
            /// jump when a state, a class or a signal changes it: CSS's
            /// `transition`. An array of none has nothing move.
            fn transition(
                mut self,
                transitions: impl AsRef<[Transition]>,
            ) -> Self {
                let all = Transition::declare(transitions.as_ref());
                for declaration in all {
                    self.base_mut().declare(declaration);
                }
                self
            }

            /// Sets how far each side is from its containing block's,
            /// once [`position`](Self::position) isn't static.
            fn inset<M>(
                mut self,
                value: impl IntoProp<Self, Sides<Extent>, M>,
            ) -> Self {
                let sides = [
                    Declaration::Top,
                    Declaration::Right,
                    Declaration::Bottom,
                    Declaration::Left,
                ];
                value.set(&mut self, Sides(sides));
                self
            }

            /// Sets the margin of each side. `auto()` takes what is to
            /// spare: the same on both sides centres it.
            fn margin<M>(
                mut self,
                value: impl IntoProp<Self, Sides<Extent>, M>,
            ) -> Self {
                let sides = [
                    Declaration::MarginTop,
                    Declaration::MarginRight,
                    Declaration::MarginBottom,
                    Declaration::MarginLeft,
                ];
                value.set(&mut self, Sides(sides));
                self
            }

            /// Sets the padding of each side.
            fn padding<M>(
                mut self,
                value: impl IntoProp<Self, Sides<Length>, M>,
            ) -> Self {
                let sides = [
                    Declaration::PaddingTop,
                    Declaration::PaddingRight,
                    Declaration::PaddingBottom,
                    Declaration::PaddingLeft,
                ];
                value.set(&mut self, Sides(sides));
                self
            }

            /// Sets the border's width on each side.
            fn border_width<M>(
                mut self,
                value: impl IntoProp<Self, Sides<Length>, M>,
            ) -> Self {
                let sides = [
                    Declaration::BorderTopWidth,
                    Declaration::BorderRightWidth,
                    Declaration::BorderBottomWidth,
                    Declaration::BorderLeftWidth,
                ];
                value.set(&mut self, Sides(sides));
                self
            }

            /// Sets the border's colour on each side: its text's, unless
            /// set.
            fn border_color<M>(
                mut self,
                value: impl IntoProp<Self, Sides<ColorValue>, M>,
            ) -> Self {
                let sides = [
                    Declaration::BorderTopColor,
                    Declaration::BorderRightColor,
                    Declaration::BorderBottomColor,
                    Declaration::BorderLeftColor,
                ];
                value.set(&mut self, Sides(sides));
                self
            }

            /// Sets each corner's radius: one for all, or four from the
            /// top left, clockwise. Two or three mean what they do in
            /// CSS.
            fn border_radius<M>(
                mut self,
                value: impl IntoProp<Self, Sides<Length>, M>,
            ) -> Self {
                let sides = [
                    Declaration::BorderTopLeftRadius,
                    Declaration::BorderTopRightRadius,
                    Declaration::BorderBottomRightRadius,
                    Declaration::BorderBottomLeftRadius,
                ];
                value.set(&mut self, Sides(sides));
                self
            }

            /// Sets what is behind its content: a colour, a gradient,
            /// several with the first on top, or `(gradients, colour)`.
            /// As CSS's `background`, it sets both
            /// [`background_color`](Self::background_color) and
            /// [`background_image`](Self::background_image), so a colour
            /// alone takes any gradients away.
            fn background<M>(
                mut self,
                value: impl IntoProp<Self, BackgroundParts, M>,
            ) -> Self {
                value.set(&mut self, BackgroundParts);
                self
            }

            /// Sets the space between both rows and columns.
            fn gap<M>(
                mut self,
                value: impl IntoProp<Self, One<Length>, M>,
            ) -> Self {
                let both =
                    One(&[Declaration::RowGap, Declaration::ColumnGap]);
                value.set(&mut self, both);
                self
            }

            /// Sets both how long interest in it is shown before
            /// [what it is for](Self::interest_delay_start) opens, and
            /// lost before that closes: CSS's `interest-delay`.
            fn interest_delay<M>(
                mut self,
                value: impl IntoProp<Self, One<InterestDelay>, M>,
            ) -> Self {
                let both = One(&[
                    Declaration::InterestDelayStart,
                    Declaration::InterestDelayEnd,
                ]);
                value.set(&mut self, both);
                self
            }

            /// Styles it, with `change`, while a pointer is over it or
            /// something in it: `:hover`.
            fn hover(self, change: impl FnOnce(Style) -> Style) -> Self {
                self.when(State::HOVER, change)
            }

            /// Styles it while it, or something in it, is pressed:
            /// `:active`.
            fn active(self, change: impl FnOnce(Style) -> Style) -> Self {
                self.when(State::ACTIVE, change)
            }

            /// Styles it while it has focus that should show:
            /// `:focus-visible`.
            fn focus_visible(
                self,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                self.when(State::FOCUS_VISIBLE, change)
            }

            /// Styles it while it, or something it is in, is disabled:
            /// `:disabled`. To disable it, use the builders'
            /// `set_disabled`.
            fn disabled(
                self,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                self.when(State::DISABLED, change)
            }

            /// Styles it while it is a checkbox that is neither on nor
            /// off: `:indeterminate`.
            fn indeterminate(
                self,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                self.when(State::INDETERMINATE, change)
            }

            /// Styles it while it is a checkbox, a radio button or a switch
            /// that is on: `:checked`.
            fn checked(
                self,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                self.when(State::CHECKED, change)
            }

            /// Styles it while it is an open popover: `:popover-open`.
            fn popover_open(
                self,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                self.when(State::POPOVER_OPEN, change)
            }

            /// Styles it while it is an open dialog, which nothing outside
            /// it can be reached past: `:modal`.
            fn modal(self, change: impl FnOnce(Style) -> Style) -> Self {
                self.when(State::MODAL, change)
            }

            /// Styles it while interest is shown in it, and so in what it
            /// is for: `:interest-source`.
            fn interest_source(
                self,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                self.when(State::INTEREST_SOURCE, change)
            }

            /// Styles it while interest is shown in what it is for:
            /// `:interest-target`.
            fn interest_target(
                self,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                self.when(State::INTEREST_TARGET, change)
            }

            #[doc(hidden)]
            fn when(
                mut self,
                state: State,
                change: impl FnOnce(Style) -> Style,
            ) -> Self {
                let added = change(Style::new());
                self.base_mut().style_mut().merge_when(state, added);
                self
            }
        }
    };
}

properties! {
    /// How it lays out its children.
    display Display: Display => boxed display;
    /// Whether it is in the flow of its siblings, and what it is placed
    /// against if not.
    position Position: Position => boxed position;
    /// How far its top is below its containing block's, unless it is in
    /// the flow.
    top Top: Extent => boxed inset.top;
    /// How far its right side is inside its containing block's.
    right Right: Extent => boxed inset.right;
    /// How far its bottom is above its containing block's.
    bottom Bottom: Extent => boxed inset.bottom;
    /// How far its left side is inside its containing block's.
    left Left: Extent => boxed inset.left;
    /// Which siblings it is painted over: those with a lower number. For
    /// items of a flex container, and nodes whose `position` isn't
    /// static.
    z_index ZIndex: ZIndex => boxed z_index;
    /// A flex container's main axis.
    flex_direction FlexDirection: FlexDirection
        => boxed flex_direction;
    /// Whether a flex container's items wrap.
    flex_wrap FlexWrap: FlexWrap => boxed flex_wrap;
    /// Where items sit across the line.
    align_items AlignItems: Align => boxed align_items;
    /// Where this item sits across its line, or a node out of the flow
    /// between the top and the bottom it is placed against.
    align_self AlignSelf: Align => boxed align_self;
    /// Where a node out of the flow sits between the left and the right it
    /// is placed against.
    justify_self JustifySelf: Align => boxed justify_self;
    /// How items spread along the main axis.
    justify_content JustifyContent: Justify => boxed justify_content;
    /// How much of a flex line's spare space it takes.
    flex_grow FlexGrow: f64 => boxed flex_grow;
    /// How much it gives up when a flex line is too full.
    flex_shrink FlexShrink: f64 => boxed flex_shrink;
    /// Its size along the main axis before growing or shrinking.
    flex_basis FlexBasis: Extent => boxed flex_basis;
    /// Its width, padding and border included.
    width Width: Extent => boxed width;
    /// Its height, padding and border included.
    height Height: Extent => boxed height;
    /// The least width it may have.
    min_width MinWidth: Extent => boxed min_width;
    /// The least height it may have.
    min_height MinHeight: Extent => boxed min_height;
    /// The most width it may have; `auto` for no limit.
    max_width MaxWidth: Extent => boxed max_width;
    /// The most height it may have; `auto` for no limit.
    max_height MaxHeight: Extent => boxed max_height;
    /// Space above its border.
    margin_top MarginTop: Extent => boxed margin.top;
    /// Space right of its border.
    margin_right MarginRight: Extent => boxed margin.right;
    /// Space below its border.
    margin_bottom MarginBottom: Extent => boxed margin.bottom;
    /// Space left of its border.
    margin_left MarginLeft: Extent => boxed margin.left;
    /// Space inside its top border.
    padding_top PaddingTop: Length => boxed padding.top;
    /// Space inside its right border.
    padding_right PaddingRight: Length => boxed padding.right;
    /// Space inside its bottom border.
    padding_bottom PaddingBottom: Length => boxed padding.bottom;
    /// Space inside its left border.
    padding_left PaddingLeft: Length => boxed padding.left;
    /// Its top border's width.
    border_top_width BorderTopWidth: Length
        => boxed border_width.top;
    /// Its right border's width.
    border_right_width BorderRightWidth: Length
        => boxed border_width.right;
    /// Its bottom border's width.
    border_bottom_width BorderBottomWidth: Length
        => boxed border_width.bottom;
    /// Its left border's width.
    border_left_width BorderLeftWidth: Length
        => boxed border_width.left;
    /// Its top border's colour: its text's, unless set.
    border_top_color BorderTopColor: ColorValue
        => boxed border_color.top;
    /// Its right border's colour: its text's, unless set.
    border_right_color BorderRightColor: ColorValue
        => boxed border_color.right;
    /// Its bottom border's colour: its text's, unless set.
    border_bottom_color BorderBottomColor: ColorValue
        => boxed border_color.bottom;
    /// Its left border's colour: its text's, unless set.
    border_left_color BorderLeftColor: ColorValue
        => boxed border_color.left;
    /// Its top left corner's radius.
    border_top_left_radius BorderTopLeftRadius: Length
        => boxed border_radius.top_left;
    /// Its top right corner's radius.
    border_top_right_radius BorderTopRightRadius: Length
        => boxed border_radius.top_right;
    /// Its bottom right corner's radius.
    border_bottom_right_radius BorderBottomRightRadius: Length
        => boxed border_radius.bottom_right;
    /// Its bottom left corner's radius.
    border_bottom_left_radius BorderBottomLeftRadius: Length
        => boxed border_radius.bottom_left;
    /// Space between a container's columns.
    column_gap ColumnGap: Length => boxed column_gap;
    /// Space between a container's rows.
    row_gap RowGap: Length => boxed row_gap;
    /// The names it is an anchor by, for others to be placed by.
    anchor_name AnchorName: AnchorNames => anchoring names;
    /// Which names of the anchors in it only what is in it too can use, so
    /// that each of several alike finds its own.
    anchor_scope AnchorScope: AnchorScope => anchoring scope;
    /// The anchor it is placed by, where nothing names another: a name, or
    /// on a node, a `NodeRef` to any.
    position_anchor PositionAnchor: PositionAnchor
        => anchoring anchor;
    /// Which part of what is around its anchor it is placed in.
    position_area PositionArea: PositionArea => anchoring area;
    /// How else to place it, tried in turn where it would stick out of
    /// what it is placed in.
    position_try_fallbacks PositionTryFallbacks: PositionTries
        => tries fallbacks;
    /// Whether the one of those with the most room is tried first.
    position_try_order PositionTryOrder: PositionTryOrder
        => anchoring order;
    /// Where it is hidden, as when its anchor is scrolled out of sight.
    position_visibility PositionVisibility: PositionVisibility
        => anchoring visibility;
    /// How long a pointer or focus is on it before what it is
    /// `interest_for` opens.
    interest_delay_start InterestDelayStart: InterestDelay
        => boxed interest_delay_start;
    /// How long both have been off it, and off what it is `interest_for`,
    /// before that closes.
    interest_delay_end InterestDelayEnd: InterestDelay
        => boxed interest_delay_end;
    /// Whether content past its sides is drawn, or scrolled. Set both
    /// axes at once with [`overflow`](Styled::overflow).
    overflow_x OverflowX: Overflow => boxed overflow_x;
    /// Whether content past its top and bottom is drawn, or scrolled.
    overflow_y OverflowY: Overflow => boxed overflow_y;
    /// How a line of text too long for it ends. For this,
    /// [`overflow_x`](Styled::overflow_x) must cut it off, and
    /// [`white_space`](Styled::white_space) keep it on one line.
    text_overflow TextOverflow: TextOverflow => boxed text_overflow;
    /// Which space above and below text its box leaves out, so that
    /// centring it centres its letters. Trimmed to what
    /// [`text_box_edge`](Styled::text_box_edge) says; set both at once
    /// with [`text_box`](Styled::text_box).
    ///
    /// It is for the node's own text, or text directly in it: also in a
    /// flex container, where CSS would have an element around the text.
    /// It doesn't go through to the text of a node in it.
    text_box_trim TextBoxTrim: TextBoxTrim => boxed text_box_trim;
    /// How wide its scrollbars are; `ScrollbarWidth::None` hides them,
    /// and it scrolls all the same.
    scrollbar_width ScrollbarWidth: ScrollbarWidth
        => boxed scrollbar_width;
    /// How long after its content stops moving its scrollbars still
    /// match `:scrolling`: 800 ms, unless set. Not in CSS.
    scrollbar_idle ScrollbarIdle: Time => boxed scrollbar_idle;
    /// The colour of its scrollbars' thumbs, and those of all in it. Set
    /// both colours at once with
    /// [`scrollbar_color`](Styled::scrollbar_color).
    scrollbar_thumb_color ScrollbarThumbColor: ColorValue
        => text scrollbar_thumb_color;
    /// The colour of its scrollbars' tracks, and those of all in it.
    scrollbar_track_color ScrollbarTrackColor: ColorValue
        => text scrollbar_track_color;
    /// Whether it shows. Hidden, it keeps its place.
    visibility Visibility: Visibility => presence visibility;
    /// Whether the pointer finds it.
    pointer_events PointerEvents: PointerEvents
        => presence pointer_events;
    /// What the pointer looks like over it.
    cursor Cursor: Cursor => presence cursor;
    /// Whether the pointer can select text in it.
    user_select UserSelect: UserSelect => presence user_select;
    /// How far it is moved from where it was laid out, with all in it, and
    /// moving nothing around it: `(x, y)`, or `x` alone. A percentage is of
    /// its own size.
    translate Translate: Translate => boxed translate;
    /// How much of it, and all in it, shows, from 0 to 1. They fade as
    /// one picture, so what overlaps in it doesn't show through.
    opacity Opacity: f64 => boxed opacity;
    /// The shadows its box casts, the first on top.
    box_shadow BoxShadow: Shadows => boxed box_shadow;
    /// The width of the line drawn around it, which takes no space.
    outline_width OutlineWidth: Length => boxed outline_width;
    /// Its outline's colour: its text's, unless set.
    outline_color OutlineColor: ColorValue => boxed outline_color;
    /// How far outside its border its outline is.
    outline_offset OutlineOffset: Length => boxed outline_offset;
    /// The colour behind its content.
    background_color BackgroundColor: ColorValue
        => boxed background_color;
    /// The gradients over that colour, the first on top.
    background_image BackgroundImage: Gradients
        => boxed background_image;
    /// Whether its colour and gradients go under its border, or stop at
    /// it.
    background_clip BackgroundClip: BackgroundClip
        => boxed background_clip;
    /// The colour of text in it.
    color Color: ColorValue => text color;
    /// The font families of text in it, best first.
    font_family FontFamily: FontFamily => text font_family;
    /// The font size of text in it.
    font_size FontSize: Length => text font_size;
    /// The weight of text in it, 1 to 1000: 400 is normal, 700 bold.
    font_weight FontWeight: f64 => text font_weight;
    /// Whether text in it is italic.
    font_style FontStyle: FontStyle => text italic;
    /// The distance between baselines, in font sizes.
    line_height LineHeight: f64 => text line_height;
    /// Extra space after each character.
    letter_spacing LetterSpacing: Length => text letter_spacing;
    /// How digits are set.
    font_variant_numeric FontVariantNumeric: FontVariantNumeric
        => text tabular_nums;
    /// Where lines of text sit in their box.
    text_align TextAlign: TextAlign => text text_align;
    /// Whether lines of text wrap.
    white_space WhiteSpace: WhiteSpace => text white_space;
    /// Which parts of its letters
    /// [`text_box_trim`](Styled::text_box_trim) trims text in it to.
    text_box_edge TextBoxEdge: TextBoxEdge => text text_box_edge;
    /// Which properties move to a new value rather than jump. Set all
    /// there is to a transition at once with
    /// [`transition`](Styled::transition).
    transition_property TransitionProperty: List<Properties>
        => transition property;
    /// How long each takes.
    transition_duration TransitionDuration: List<Time>
        => transition duration;
    /// How each goes with time.
    transition_timing_function TransitionTimingFunction: List<Easing>
        => transition timing_function;
    /// How long after the change each starts.
    transition_delay TransitionDelay: List<Time> => transition delay;
    /// Whether properties with nothing between their values take part.
    transition_behavior TransitionBehavior: List<TransitionBehavior>
        => transition behavior;
}

/// Whether `css`, a property's name in CSS, is that of the method `rust`.
#[cfg(feature = "parse")]
fn is_method(css: &str, rust: &str) -> bool {
    let dashed =
        rust.bytes().map(|b| if b == b'_' { b'-' } else { b });
    css.bytes().eq(dashed)
}

/// A set of [properties](Property).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Properties(u128);

impl Properties {
    /// No properties.
    pub const NONE: Self = Self(0);

    /// Those whose places in the table `bits` has set: what the macros
    /// write.
    #[doc(hidden)]
    #[must_use]
    pub const fn from_bits(bits: u128) -> Self {
        Self(bits)
    }

    /// This as bits.
    #[doc(hidden)]
    #[must_use]
    pub const fn bits(self) -> u128 {
        self.0
    }

    /// Whether `property` is one of them.
    #[must_use]
    pub const fn contains(self, property: Property) -> bool {
        self.0 >> property as u32 & 1 != 0
    }

    /// Each of them, in the table's order.
    pub fn iter(self) -> impl Iterator<Item = Property> {
        let mut left = self.0;
        std::iter::from_fn(move || {
            let at = left.trailing_zeros();
            // Takes it out.
            left &= left.checked_sub(1)?;
            Some(Property::ALL[at as usize])
        })
    }

    /// Adds those in `other`.
    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    /// Takes out those in `other`.
    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    /// Whether `declaration` sets one of them.
    pub(super) fn has(self, declaration: &Declaration) -> bool {
        declaration
            .property()
            .is_some_and(|property| self.0 & property.0 != 0)
    }
}

impl From<Property> for Properties {
    fn from(property: Property) -> Self {
        Self(1 << property as u32)
    }
}

impl<const N: usize> From<[Property; N]> for Properties {
    fn from(properties: [Property; N]) -> Self {
        properties.into_iter().collect()
    }
}

impl FromIterator<Property> for Properties {
    fn from_iter<I: IntoIterator<Item = Property>>(all: I) -> Self {
        let bits = all.into_iter().map(|p| 1 << p as u32);
        Self(bits.fold(0, |all, bit: u128| all | bit))
    }
}

impl BitOr for Properties {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitAnd for Properties {
    type Output = Self;

    fn bitand(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

impl fmt::Debug for Properties {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::ALL {
            return f.write_str("ALL");
        }
        f.debug_set().entries(self.iter()).finish()
    }
}

/// How one [`Style`] differs from another.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difference {
    /// Not at all.
    None,
    /// Only in what it sets these to, which nothing else it computes
    /// depends on.
    Values(Properties),
    /// In more than that, so all of it may compute differently.
    Whole,
}

impl Declaration {
    /// The property it sets, in a set; empty for a custom one.
    pub(super) fn properties(&self) -> Properties {
        self.property().unwrap_or_default()
    }

    /// What setting a node's property to this instead of `before`
    /// changes.
    fn difference(&self, before: &Self) -> Difference {
        if self == before {
            return Difference::None;
        }
        match self.property() {
            Some(property) if !self.reaches_others() => {
                Difference::Values(property)
            }
            _ => Difference::Whole,
        }
    }

    /// Whether other properties are worked out from this one's value:
    /// `em` from the font size, `currentcolor` from the colour, anything
    /// from a variable, a node's transitions from all that is said of
    /// them, and whether a border or an outline takes the
    /// text's colour from whether it has a width.
    fn reaches_others(&self) -> bool {
        matches!(
            self,
            Self::Var(..)
                | Self::FontSize(_)
                | Self::Color(_)
                | Self::BorderTopWidth(_)
                | Self::BorderRightWidth(_)
                | Self::BorderBottomWidth(_)
                | Self::BorderLeftWidth(_)
                | Self::OutlineWidth(_)
                | Self::TransitionProperty(_)
                | Self::TransitionDuration(_)
                | Self::TransitionTimingFunction(_)
                | Self::TransitionDelay(_)
                | Self::TransitionBehavior(_)
        )
    }

    /// Whether this and `other` set the same property.
    pub(crate) fn same_property(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Var(a, _), Self::Var(b, _)) => a == b,
            _ => mem::discriminant(self) == mem::discriminant(other),
        }
    }
}

/// What a node is styled with: CSS properties set to values, some only
/// in a [state](Styled::hover), and custom properties for what is in it.
///
/// Made as the builders are, with [`Styled`]'s methods, and kept as a
/// value to use on several nodes:
///
/// ```
/// use scenery_ui_style::{Style, Styled, px, var};
///
/// fn chip() -> Style {
///     Style::new()
///         .padding((px(2.0), px(8.0)))
///         .border_radius(px(9.0))
///         .background(var("surface"))
///         .hover(|s| s.background(var("surface-hover")))
/// }
///
/// let wide = chip().width(px(120.0));
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct Style {
    /// Each with the states it needs, those needing fewer first: CSS's
    /// order, where `:hover` is more specific than nothing.
    declarations: Vec<(State, Declaration)>,
    /// Every state some declaration needs.
    states: State,
}

/// What [`Styled`]'s methods change.
#[doc(hidden)]
pub trait StyleBase {
    /// The style itself.
    fn style_mut(&mut self) -> &mut Style;

    /// Sets one property, in place of what set it before.
    fn declare(&mut self, declaration: Declaration);
}

impl StyleBase for Style {
    fn style_mut(&mut self) -> &mut Style {
        self
    }

    fn declare(&mut self, declaration: Declaration) {
        self.insert(State::NONE, declaration);
    }
}

/// Anything that is one node: each kind of builder, and a control made on
/// one.
///
/// Saying which node a type is gives it every method of a node:
/// [`Styled`]'s, for CSS's properties, [`Tailwind`](crate::Tailwind)'s,
/// and `scenery_ui`'s `NodeBuilder`, for classes, handlers and what
/// assistive technology is told.
pub trait AsNode: Sized {
    /// What those methods change.
    type Node: StyleBase;

    /// The node.
    fn node_mut(&mut self) -> &mut Self::Node;
}

impl<T: AsNode> Styled for T {
    type Base = T::Node;

    fn base_mut(&mut self) -> &mut T::Node {
        self.node_mut()
    }
}

impl Styled for Style {
    type Base = Self;

    fn base_mut(&mut self) -> &mut Self {
        self
    }
}

impl Style {
    /// A style that sets nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every state some declaration needs: a node restyles when it
    /// gains or loses one.
    #[doc(hidden)]
    #[must_use]
    pub fn states(&self) -> State {
        self.states
    }

    #[doc(hidden)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.declarations.is_empty()
    }

    /// What changes for a node styled by this when `after` takes its
    /// place.
    #[doc(hidden)]
    #[must_use]
    pub fn difference(&self, after: &Self) -> Difference {
        if self.declarations.len() != after.declarations.len() {
            return Difference::Whole;
        }
        let mut changed = Properties::NONE;
        for ((needs, before), (needs_after, after)) in
            self.declarations.iter().zip(&after.declarations)
        {
            if needs != needs_after || !before.same_property(after) {
                return Difference::Whole;
            }
            match after.difference(before) {
                Difference::None => {}
                Difference::Values(property) => {
                    changed.insert(property);
                }
                Difference::Whole => return Difference::Whole,
            }
        }
        if changed == Properties::NONE {
            Difference::None
        } else {
            Difference::Values(changed)
        }
    }

    /// Adds all `other` sets, over what this does.
    #[doc(hidden)]
    pub fn merge(&mut self, other: Self) {
        if self.is_empty() {
            *self = other;
        } else {
            self.merge_when(State::NONE, other);
        }
    }

    fn merge_when(&mut self, state: State, other: Self) {
        for (needs, declaration) in other.declarations {
            self.insert(state | needs, declaration);
        }
    }

    /// Sets one property, in any state. Returns how that changes what
    /// this does.
    #[doc(hidden)]
    pub fn replace(
        &mut self,
        declaration: Declaration,
    ) -> Difference {
        // Those that need no state come first.
        let held = self
            .declarations
            .iter_mut()
            .take_while(|(needs, _)| *needs == State::NONE)
            .find(|(_, held)| held.same_property(&declaration));
        match held {
            Some((_, held)) => {
                let difference = declaration.difference(held);
                if difference != Difference::None {
                    *held = declaration;
                }
                difference
            }
            None => {
                self.insert(State::NONE, declaration);
                Difference::Whole
            }
        }
    }

    /// What this sets in any state.
    #[doc(hidden)]
    pub fn declarations(&self) -> impl Iterator<Item = &Declaration> {
        self.holding(State::NONE)
    }

    /// Adds `declaration` after those needing no more states, in place of
    /// the same property's in the same states.
    fn insert(&mut self, needs: State, declaration: Declaration) {
        let count = |needs: State| needs.bits().count_ones();
        if let Some(at) =
            self.declarations.iter().position(|(n, d)| {
                *n == needs && d.same_property(&declaration)
            })
        {
            // It goes after any as specific in another state, which it
            // is now over. With none, its place can stay.
            let stays =
                self.declarations[at..].iter().all(|(n, _)| {
                    *n == needs || count(*n) > count(needs)
                });
            if stays {
                self.declarations[at].1 = declaration;
                return;
            }
            self.declarations.remove(at);
        }
        let at = self
            .declarations
            .partition_point(|(n, _)| count(*n) <= count(needs));
        self.declarations.insert(at, (needs, declaration));
        self.states |= needs;
    }

    /// The declarations that hold in `state`, each over those before.
    #[doc(hidden)]
    pub fn holding(
        &self,
        state: State,
    ) -> impl Iterator<Item = &Declaration> {
        self.declarations
            .iter()
            .filter(move |(needs, _)| state.contains(*needs))
            .map(|(_, declaration)| declaration)
    }
}
