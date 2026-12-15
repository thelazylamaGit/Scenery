//! Layout: flex rows and columns that place their children, built with
//! flat setters or a reusable [`Layout`], and animated through
//! [`Handle::layout`]. The design is in `docs/layout.md`.

use kurbo::Insets;
use motiongfx::prelude::{Interpolation, Path};
use scenery_2d::{Align, Direction, Justify, Layout, NodeId};

use super::{
    Group, Handle, Model2d, Node2d, Object, Rectangle, Spawn,
};
use crate::{Input, Property, Target, World, WorldObject};

/// Objects that can lay out their children: groups, which take the size
/// their children need, and rectangles, which keep their own and draw
/// behind them. Every object can be laid out as an item of one.
pub trait Layoutable: Node2d {}

impl Layoutable for Group {}
impl Layoutable for Rectangle {}

/// A field of a node's layout.
pub type LayoutField<V, F> = Target<NodeId, Layout, V, F>;

/// A node's whole layout, as [`Handle::layout`] returns it.
pub type LayoutTarget = LayoutField<Layout, fields::layout::Marker>;

/// Setters every object has, for its place in a container: a
/// [`Layout`] whole, and the item settings.
///
/// A layout works like a CSS class, and the flat setters like inline
/// styles: `Group::new().layout(row).gap(32.0)` takes `row`, then a
/// larger gap. Later calls win. A layout that follows a source is written
/// whole each frame, so set the values it should override with sources of
/// their own.
impl<T: Node2d, M: Model2d> Object<T, M> {
    /// Lay out with `layout`: a fixed [`Layout`] (a reusable class), or a
    /// source for it to follow. With a direction it places its children;
    /// as a child of a container, its item settings place it.
    ///
    /// ```
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let row = Layout::new().flex_row().gap(20.0).align_items(Align::Center);
    /// let mut scene = Scene::new();
    /// let cards = scene.add(Group::new().layout(row));
    /// let wide = scene.add(Group::new().layout(row).gap(32.0));
    /// # let _ = (cards, wide);
    /// ```
    pub fn layout(self, layout: impl Into<Input<M, Layout>>) -> Self {
        self.layout_field(
            layout,
            motiongfx::path!(Spawn::<T>.layout),
            |handle| handle.layout().into(),
        )
    }

    /// As an item, take `grow` shares of the space its container has
    /// left along its direction (CSS's `flex-grow`; 0 takes none).
    pub fn grow(self, grow: impl Into<Input<M, f64>>) -> Self {
        self.layout_field(
            grow,
            motiongfx::path!(Spawn::<T>.layout.grow),
            |handle| handle.layout().grow().into(),
        )
    }

    /// As an item, give up `shrink` shares when its siblings don't fit
    /// (CSS's `flex-shrink`; 1 by default, 0 never shrinks).
    pub fn shrink(self, shrink: impl Into<Input<M, f64>>) -> Self {
        self.layout_field(
            shrink,
            motiongfx::path!(Spawn::<T>.layout.shrink),
            |handle| handle.layout().shrink().into(),
        )
    }

    /// As an item, sit across its container's direction by `align`,
    /// instead of the container's [`align_items`](Self::align_items).
    pub fn align_self(self, align: Align) -> Self {
        self.layout_field(
            Some(align),
            motiongfx::path!(Spawn::<T>.layout.align_self),
            |handle| handle.layout().align_self().into(),
        )
    }

    /// Set one value of the layout, marking the object laid out.
    fn layout_field<V, F>(
        mut self,
        value: impl Into<Input<M, V>>,
        path: Path<Spawn<T>, V>,
        target: F,
    ) -> Self
    where
        V: Clone + PartialEq + motiongfx::prelude::ThreadSafe,
        F: Fn(Handle<T>) -> Property<NodeId, Layout, V>
            + motiongfx::prelude::ThreadSafe,
    {
        self.state_mut().has_layout = true;
        self.property(value, path, target)
    }
}

/// Setters of containers, for how they place their children: CSS's
/// flexbox names.
impl<T: Layoutable, M: Model2d> Object<T, M> {
    /// Place children left to right (`display: flex`).
    pub fn flex_row(self) -> Self {
        self.flex_direction(Direction::Row)
    }

    /// Place children top to bottom (`flex-direction: column`).
    pub fn flex_col(self) -> Self {
        self.flex_direction(Direction::Column)
    }

    fn flex_direction(self, direction: Direction) -> Self {
        self.layout_field(
            Some(direction),
            motiongfx::path!(Spawn::<T>.layout.direction),
            |handle| handle.layout().direction().into(),
        )
    }

    /// Wrap children onto more lines when they don't fit
    /// (`flex-wrap: wrap`).
    pub fn wrap(self) -> Self {
        self.layout_field(
            true,
            motiongfx::path!(Spawn::<T>.layout.wrap),
            |handle| handle.layout().wrap().into(),
        )
    }

    /// Leave `gap` canvas units between neighbouring children: fixed, or
    /// a source to follow.
    pub fn gap(self, gap: impl Into<Input<M, f64>>) -> Self {
        self.layout_field(
            gap,
            motiongfx::path!(Spawn::<T>.layout.gap),
            |handle| handle.layout().gap().into(),
        )
    }

    /// Keep children `padding` inside the edges: one value for every
    /// side, `(horizontal, vertical)`, `(left, top, right, bottom)`, or a
    /// source to follow.
    pub fn padding(
        self,
        padding: impl Into<Input<M, Insets>>,
    ) -> Self {
        self.layout_field(
            padding,
            motiongfx::path!(Spawn::<T>.layout.padding),
            |handle| handle.layout().padding().into(),
        )
    }

    /// Place children across the direction by `align`
    /// (`align-items`; [`Align::Stretch`] by default).
    pub fn align_items(
        self,
        align: impl Into<Input<M, Align>>,
    ) -> Self {
        self.layout_field(
            align,
            motiongfx::path!(Spawn::<T>.layout.align_items),
            |handle| handle.layout().align_items().into(),
        )
    }

    /// Share the space left along the direction by `justify`
    /// (`justify-content`).
    pub fn justify_content(
        self,
        justify: impl Into<Input<M, Justify>>,
    ) -> Self {
        self.layout_field(
            justify,
            motiongfx::path!(Spawn::<T>.layout.justify_content),
            |handle| handle.layout().justify_content().into(),
        )
    }
}

impl<M: 'static> From<f64> for Input<M, Insets> {
    /// The same padding on every side.
    fn from(padding: f64) -> Self {
        Self::from(Insets::uniform(padding))
    }
}

impl<M: 'static> From<(f64, f64)> for Input<M, Insets> {
    /// Horizontal, then vertical padding.
    fn from(padding: (f64, f64)) -> Self {
        Self::from(Insets::from(padding))
    }
}

impl<M: 'static> From<(f64, f64, f64, f64)> for Input<M, Insets> {
    /// Left, top, right and bottom padding, as the canvas shows them.
    fn from(padding: (f64, f64, f64, f64)) -> Self {
        Self::from(Insets::from(padding))
    }
}

/// Methods of every object's handle.
impl<T: Node2d> Handle<T> {
    /// The object's layout, to animate, read or follow; its values are
    /// [`gap`](LayoutTarget::gap), [`padding`](LayoutTarget::padding),
    /// [`grow`](LayoutTarget::grow) and the rest. Animate one value for a
    /// continuous change: layout runs again on every frame it changes, so
    /// siblings make room as it goes.
    ///
    /// ```
    /// use motiongfx::prelude::s;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let row = scene.add(Group::new().flex_row().gap(10.0));
    /// let [a, b] = [(); 2].map(|()| scene.add_to(row, Rectangle::new(20.0, 20.0)));
    /// let mut compiled = scene.compile([row.layout().gap().to(50.0).over(s(1))]);
    /// compiled.sample(s(1));
    /// assert_eq!(compiled[row.layout().gap()], 50.0);
    /// // Painting updates the world, which lays it out; so does this.
    /// let mut world = compiled.model().clone();
    /// world.update();
    /// let x = |item| world.layout_offset(item).unwrap().x;
    /// assert_eq!(x(b) - x(a), 70.0);
    /// ```
    ///
    /// Animating the whole layout (`.to(column)`) interpolates its
    /// numbers and switches its direction, alignment and wrapping
    /// halfway; boxes that move with such a switch will animate there in
    /// a later step (see `docs/layout.md`).
    ///
    /// An object given no layout has the defaults ([`Layout::new`]): an
    /// item's `grow` can be animated without setting a layout first.
    pub fn layout(self) -> LayoutTarget {
        Target::new(self.id.into())
    }
}

/// The values of one node's layout, from [`Handle::layout`].
impl LayoutTarget {
    /// Space between neighbouring children, in canvas units.
    pub fn gap(self) -> LayoutField<f64, fields::gap::Marker> {
        Target::new(self.id())
    }

    /// Space between the node's edges and its children.
    pub fn padding(
        self,
    ) -> LayoutField<Insets, fields::padding::Marker> {
        Target::new(self.id())
    }

    /// As an item, its share of the space left (`flex-grow`).
    pub fn grow(self) -> LayoutField<f64, fields::grow::Marker> {
        Target::new(self.id())
    }

    /// As an item, its share of the space given up (`flex-shrink`).
    pub fn shrink(self) -> LayoutField<f64, fields::shrink::Marker> {
        Target::new(self.id())
    }

    /// The direction children are placed in, if any: it switches rather
    /// than blends.
    pub fn direction(
        self,
    ) -> LayoutField<Option<Direction>, fields::direction::Marker>
    {
        Target::new(self.id())
    }

    /// Whether children wrap: it switches rather than blends.
    pub fn wrap(self) -> LayoutField<bool, fields::wrap::Marker> {
        Target::new(self.id())
    }

    /// How children are placed across the direction: it switches rather
    /// than blends.
    pub fn align_items(
        self,
    ) -> LayoutField<Align, fields::align_items::Marker> {
        Target::new(self.id())
    }

    /// How children share the space left: it switches rather than
    /// blends.
    pub fn justify_content(
        self,
    ) -> LayoutField<Justify, fields::justify_content::Marker> {
        Target::new(self.id())
    }

    /// As an item, how it is placed across its container's direction: it
    /// switches rather than blends.
    pub fn align_self(
        self,
    ) -> LayoutField<Option<Align>, fields::align_self::Marker> {
        Target::new(self.id())
    }
}

/// A node's layout; the defaults for a node given none, which writing
/// gives it.
impl<M: Model2d> WorldObject<NodeId, M> for Layout {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        let canvas = world.model().canvas();
        if !canvas.contains(id) {
            return None;
        }
        const DEFAULT: Layout = Layout::new();
        Some(canvas.layout(id).unwrap_or(&DEFAULT))
    }

    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        let canvas = world.model_mut().canvas_mut();
        if !canvas.contains(id) {
            return None;
        }
        canvas.layout_mut(id)
    }
}

/// The interpolation marker for layouts and their padding, which the
/// orphan rule requires since neither the trait nor the types are this
/// crate's.
enum LayoutInterp {}

/// Each side interpolates.
impl Interpolation<LayoutInterp> for Insets {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let t = f64::from(t);
        let lerp = |a: f64, b: f64| a + (b - a) * t;
        Insets::new(
            lerp(a.x0, b.x0),
            lerp(a.y0, b.y0),
            lerp(a.x1, b.x1),
            lerp(a.y1, b.y1),
        )
    }
}

/// The numbers interpolate; direction, wrapping and alignment switch
/// halfway, as CSS switches values it can't blend.
impl Interpolation<LayoutInterp> for Layout {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let lerp = |a: f64, b: f64| a + (b - a) * f64::from(t);
        let switched = if t < 0.5 { a } else { b };
        Layout {
            gap: lerp(a.gap, b.gap),
            padding: <Insets as Interpolation<LayoutInterp>>::interp(
                &a.padding, &b.padding, t,
            ),
            grow: lerp(a.grow, b.grow),
            shrink: lerp(a.shrink, b.shrink),
            ..*switched
        }
    }
}

/// The animatable values of a node's layout.
pub mod fields {
    use super::{Align, Direction, Insets, Justify, Layout};
    crate::canvas::node::markers!(Layout;
        layout: Layout => new(Layout);
        gap: f64 => new(Layout.gap);
        padding: Insets => new(Layout.padding);
        grow: f64 => new(Layout.grow);
        shrink: f64 => new(Layout.shrink);
        direction: Option<Direction> => discrete(Layout.direction);
        wrap: bool => discrete(Layout.wrap);
        align_items: Align => discrete(Layout.align_items);
        justify_content: Justify => discrete(Layout.justify_content);
        align_self: Option<Align> => discrete(Layout.align_self);
    );
}

#[cfg(test)]
mod tests {
    use motiongfx::prelude::s;

    use crate::canvas::prelude::*;
    use crate::canvas::{Direction, Insets};

    /// The sampled world, laid out as painting would.
    fn laid_out(compiled: &CompiledScene) -> scenery_2d::World {
        let mut world = compiled.model().clone();
        world.update();
        world
    }

    #[test]
    fn inline_setters_override_a_layout_used_as_a_class() {
        let row = Layout::new()
            .flex_row()
            .gap(20.0)
            .align_items(Align::End);
        let mut scene = Scene::new();
        let group = scene.add(
            Group::new().layout(row).gap(32.0).padding((4.0, 2.0)),
        );
        let card =
            scene.add_to(group, Rectangle::new(10.0, 10.0).grow(1.0));
        let compiled = scene.compile([]);
        let layout = compiled[group.layout()];
        assert_eq!(layout.direction, Some(Direction::Row));
        assert_eq!(
            (layout.gap, layout.align_items),
            (32.0, Align::End)
        );
        assert_eq!(layout.padding, Insets::new(4.0, 2.0, 4.0, 2.0));
        assert_eq!(compiled[card.layout().grow()], 1.0);
    }

    #[test]
    fn a_whole_layout_blends_its_numbers_and_switches_the_rest_halfway()
     {
        let mut scene = Scene::new();
        let group = scene.add(Group::new().flex_row().gap(10.0));
        let column = Layout::new().flex_col().gap(30.0).padding(8.0);
        let mut compiled = scene.compile([group
            .layout()
            .to(column)
            .over(s(1))
            .ease(motiongfx::prelude::ease::linear)]);
        compiled.sample(s(1) / 4);
        let early = compiled[group.layout()];
        assert_eq!(
            (early.gap, early.direction),
            (15.0, Some(Direction::Row))
        );
        assert_eq!(early.padding, Insets::uniform(2.0));
        compiled.sample(s(1) * 3 / 4);
        assert_eq!(
            compiled[group.layout().direction()],
            Some(Direction::Column)
        );
        compiled.sample(s(1));
        assert_eq!(compiled[group.layout()], column);
        // Seeking back restores the layout as built.
        compiled.sample(s(0));
        assert_eq!(
            compiled[group.layout()],
            Layout::new().flex_row().gap(10.0)
        );
    }

    #[test]
    fn layout_values_follow_signals() {
        let gap = signal(0.0);
        let mut scene = Scene::new();
        let group = scene.add(Group::new().flex_col().gap(&gap));
        let mut compiled = scene.compile([gap.to(12.0).over(s(1))]);
        compiled.sample(s(1));
        assert_eq!(compiled[group.layout().gap()], 12.0);
    }

    #[test]
    fn growing_an_item_makes_its_siblings_room() {
        let mut scene = Scene::new();
        let bar = scene.add(Rectangle::new(300.0, 40.0).flex_row());
        let a = scene.add_to(bar, Rectangle::new(50.0, 40.0));
        let b =
            scene.add_to(bar, Rectangle::new(50.0, 40.0).grow(1.0));
        let mut compiled =
            scene.compile([a.layout().grow().to(1.0).over(s(1))]);
        compiled.sample(s(0));
        let world = laid_out(&compiled);
        assert_eq!(world.laid_out_size(a).unwrap().width, 50.0);
        assert_eq!(world.laid_out_size(b).unwrap().width, 250.0);
        compiled.sample(s(1));
        let world = laid_out(&compiled);
        assert_eq!(world.laid_out_size(a).unwrap().width, 150.0);
        assert_eq!(world.layout_offset(b).unwrap().x, 75.0);
        // As written, the rectangles keep their own sizes.
        assert_eq!(compiled[a.width()], 50.0);
    }

    #[test]
    fn a_node_without_a_layout_reads_the_defaults() {
        let mut scene = Scene::new();
        let group = scene.add(Group::new());
        let compiled = scene.compile([]);
        assert_eq!(compiled[group.layout()], Layout::new());
        assert_eq!(
            compiled.model().layout(group),
            None,
            "nothing stored"
        );
    }
}
