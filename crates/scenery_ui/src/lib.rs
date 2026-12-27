//! A retained UI framework for Scenery, drawn through `scenery_render` with
//! any backend.
//!
//! A [`Ui`] keeps every node in one arena, linked into a tree per window.
//! Nodes are described with builders
//! ([`div`], [`text`], [`custom`]) and mounted; after that they are named
//! by [`NodeId`]s, which stay valid until the node is removed, and are
//! moved between parents and windows keeping their state.
//!
//! ```
//! use std::time::Duration;
//!
//! use scenery_ui::{ParentBuilder, Ui, div, text};
//!
//! let mut ui = Ui::new();
//! let window = ui.add_window();
//! let controls = ui
//!     .mount(ui.content(window), div().child(text("Play")).child("Stop"))
//!     .unwrap();
//! assert_eq!(ui.children(controls).count(), 2);
//! ui.frame(Duration::ZERO);
//! ```
//!
//! Nodes are styled with CSS's properties ([`style`]), on the builders or
//! as values shared between nodes, or by stylesheets compiled in
//! ([`include_css!`]), with states such as hover, variables and
//! inheritance.
//!
//! [`Ui::frame`] resolves styles, lays the trees out (through cephal),
//! places nodes in their windows and records what changed nodes draw, each node keeping
//! its recording until it changes; [`Ui::paint`] then draws a window into
//! any `scenery_render` sink, and [`Ui::damage`] says what changed.
//!
//! [`Ui::input`] takes a window's pointer, keyboard and text events and
//! sends them to the nodes' handlers, which the builders add
//! ([`NodeBuilder::on_click`] and the like) and a [`Widget`] has as methods.
//! The tree stays as it is while an event travels: handlers
//! [defer](EventCx::defer) changes to it until after.
//!
//! Menus, tooltips and other [popovers](Div::popover), and [`dialog()`]s,
//! open over the rest of their window from wherever they are in the tree.
//!
//! With the `reactive` feature, on by default, text, properties, classes
//! and whether a node is disabled also take closures. They are called
//! again when an [`RwSignal`] or [`Memo`] they read changes, and set only
//! what they are for. [`Ui::mount_view`] mounts a component: a function
//! that makes its state and returns its nodes. In one, [`show`] has nodes
//! there only while a condition holds, and [`each`] keeps a row for each
//! item of a list, or with [`virtualized`](Each::virtualized) for those
//! that can be seen.
//!
//! Assistive technology, such as a screen reader, is told of nodes by what
//! they are and do, and what the builders say of them ([`NodeBuilder::role`],
//! [`NodeBuilder::aria_label`] and the like). A host passes that on from
//! [`Ui::take_access_update`].
//!
//! Being built in the order [the design](https://github.com/thelazylamaGit/Scenery/blob/main/docs/scenery-ui.md)
//! sets out. This crate opens no window: `scenery_ui_winit` does.
#![warn(missing_docs)]

mod access;
pub mod arena;
mod bindable;
mod css;
/// Looking into a [`Ui`] as it runs, for tests and developer tools.
///
/// [`Ui::inspect_tree`] lists the nodes in one, and [`Ui::inspect`] says
/// all there is to say of one, with the rule each of its properties is
/// from. [`Ui::pick`] finds the one drawn at a point. [`Ui::motions`] lists what is moving. [`Ui::report_frames`] has
/// frames collect what they do, which [`Ui::frame_report`] then says.
/// Each answer can be written as text, with `{}`.
///
/// [`Ui::set_property`] changes a property where it is set, and
/// [`Ui::set_motion_rate`] slows the UI's motions down or holds them.
#[cfg(feature = "devtools")]
pub mod devtools {
    pub use crate::ui::inspect::{
        BoxModel, FrameReport, Motion, MotionKind, Moves, NodeReport,
        Pass, PropertyReport, SetPropertyError, Setting, Source,
        Tree, TreeNode,
    };
    pub use scenery_ui_style::PseudoElement;
}
#[cfg(feature = "text-input")]
mod edit;
mod element;
mod event;
#[cfg(feature = "text-input")]
mod field;
mod flags;
mod focusgroup;
pub mod harness;
mod layout;
mod node;
mod paint;
mod popup;
#[cfg(feature = "reactive")]
mod reactive;
/// What nodes look like and how they are laid out: CSS's properties, set
/// in Rust or by stylesheets.
///
/// A [`Style`](style::Style) sets properties, with
/// [`Styled`](style::Styled)'s methods (CSS's names) or
/// [`Tailwind`](style::Tailwind)'s (short ones for common settings), on
/// the builders or as a value of its own. Values can be variables
/// ([`var`](style::var)), set on any node for all in it, which is how
/// themes work. Stylesheets say the same in CSS:
/// [`include_css!`] and [`css!`].
///
/// Each [frame](Ui::frame) resolves the styles that changed into computed
/// values: a [`BoxStyle`](style::BoxStyle) for every node, and a
/// [`TextStyle`](style::TextStyle), which nodes inherit.
pub mod style {
    #[doc(inline)]
    pub use scenery_ui_style::{
        Align, Anchor, AnchorName, AnchorNames, AnchorScope,
        AnchorSide, AnchorSize, Anchoring, Angle, AnimatedValue,
        Area, BackgroundClip, BoxGradient, BoxShadow, BoxStyle,
        BoxTransition, BoxTranslate, Calc, Class, ColorScheme,
        ColorStop, ColorStops, ColorValue, ConicGradient,
        ContentSize, Corner, CubicBezier, Cursor, CursorIcon,
        Dimension, Direction, Display, Easing, Edges, Extent,
        FlexDirection, FlexWrap, FontFamily, FontStyle,
        FontVariantNumeric, Gradient, Gradients, InterestDelay,
        IntoProp, IntoRadialSize, IntoSides, IntoStop, IntoValue,
        Jump, Justify, Keyword, Length, LinearGradient, List,
        Overflow, Part, PointerEvents, Position, PositionAnchor,
        PositionArea, PositionTries, PositionTry, PositionTryOrder,
        PositionVisibility, Presence, Properties, Property,
        RadialExtent, RadialGradient, RadialShape, ScrollbarWidth,
        Shadow, Shadows, Side, Steps, Stop, StopPosition, Style,
        Styled, Stylesheet, Tailwind, TextAlign, TextBoxEdge,
        TextBoxTrim, TextOverflow, TextStyle, Time, Transition,
        TransitionBehavior, Translate, TryOption, UserSelect, Value,
        Var, VarValue, Visibility, WhiteSpace, ZIndex, anchor,
        anchor_size, auto, clamp, conic_gradient, current_color, deg,
        em, fit_content, flip_block, flip_inline, flip_start,
        linear_gradient, max, max_content, min, min_content, ms, pct,
        position_try, px, radial_gradient, rem, stop, var,
    };
}
mod space;
mod style_store;
mod text;
mod ui;
mod widget;

pub use access::{Access, AccessCx, AccessEvent};
/// The crate whose words for what nodes are to assistive technology
/// [`Access`] and [`AccessCx`] use.
pub use accesskit;
pub use accesskit::{Orientation, Role, Toggled};
pub use bindable::{Bindable, IntoBindable};
#[cfg(feature = "reactive")]
pub use bindable::{Binding, IntoBinding, bind, bind_with};
pub use element::{
    Child, Condition, Content, Custom, Dialog, Div, Element,
    IntoChild, IntoChildren, IntoNode, Label, NodeBuilder, NodeProps,
    Number, ParentBuilder, Surface, Text, Tooltip, Tristate, canvas,
    custom, dialog, div, h1, h2, h3, h4, h5, h6, hr, label, li, p,
    surface, text, ul,
};
#[cfg(feature = "text-input")]
pub use element::{TextInput, text_input};
pub use event::{
    DragData, DragEvent, DragKind, EventCx, FocusEvent, Handlers,
    Input, InterestEvent, Outcome, Phase, ScrollEvent, ScrollPhase,
    TextEvent,
};
pub use flags::Flags;
pub use focusgroup::Focusgroup;
pub use node::{NodeId, NodeKind};
pub use paint::SurfaceSlot;
pub use popup::{ClosedBy, Popover, PopoverTargetAction};
#[cfg(feature = "reactive")]
pub use reactive::{
    ArcRwSignal, Each, Effect, Memo, NodeRef, RwSignal, Selector,
    Show, each, on_cleanup, show, untrack,
};
/// The crate of the [`FontSystem`](scenery_text::FontSystem) text is set
/// with.
pub use scenery_text;
pub use scenery_ui_style::{AsNode, Tag};
#[cfg(feature = "text-input")]
pub use ui::ClipboardRequest;
#[cfg(feature = "hot-reload")]
pub use ui::ReloadError;
pub use ui::{
    ScrollbarLook, ScrollbarSize, ScrollbarStyle,
    ScrollbarVisibility, TimeoutId, TreeError, Ui, WindowId,
};
/// The crate whose pointer and keyboard events [`Input`] carries.
pub use ui_events;
/// What the macros write refers to. Nothing here is for programs to use.
#[doc(hidden)]
pub mod __private {
    pub use peniko::Color;
    pub use scenery_ui_macros::{css, include_css};
    pub use scenery_ui_style::*;
}

pub use widget::{Available, MeasureCx, PaintCx, Space, Widget};
