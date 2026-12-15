//! Layout: flex rows and columns that place their children, built with
//! flat setters or a reusable [`Layout`], and animated through
//! [`Handle::layout`]. The design is in `docs/layout.md`.

use kurbo::Insets;
use motiongfx::prelude::{Interpolation, Path};
use scenery_2d::{Align, Direction, Justify, Layout, NodeId};

use super::{
    Group, Handle, Model2d, Node2d, Object, Rectangle, Spawn,
};
use crate::{
    Animation, BindingPlan, CompiledScene, Input, Property, Source,
    Target, World, WorldObject,
};
use motiongfx::prelude::ThreadSafe;

/// Objects that can lay out their children: groups, which take the size
/// their children need, and rectangles, which keep their own and draw
/// behind them. Every object can be laid out as an item of one.
pub trait Layoutable: Node2d {}

impl Layoutable for Group {}
impl Layoutable for Rectangle {}

/// A field of a node's layout.
pub type LayoutField<V, F> = Target<NodeId, Layout, V, F>;

/// A node's whole layout, as [`Handle::layout`] returns it: animating
/// it moves each node from its old box to its new one (FLIP), and its
/// values ([`gap`](Self::gap) and the rest) animate one at a time.
#[must_use = "a layout does nothing until animated (`.to(..)`) or followed"]
#[derive(Clone, Copy, Debug)]
pub struct LayoutTarget {
    id: NodeId,
}

/// The whole layout as an ordinary field.
type WholeLayout = LayoutField<Layout, fields::layout::Marker>;

impl LayoutTarget {
    fn id(self) -> NodeId {
        self.id
    }

    /// The whole layout as a [`Property`].
    pub fn property(self) -> Property<NodeId, Layout, Layout> {
        WholeLayout::new(self.id).property()
    }
}

impl From<LayoutTarget> for Property<NodeId, Layout, Layout> {
    fn from(target: LayoutTarget) -> Self {
        target.property()
    }
}

/// Following a layout, as any field can be followed.
impl<W> Source<W> for LayoutTarget
where
    WholeLayout: Source<W>,
{
    type Value = <WholeLayout as Source<W>>::Value;
    type Prepared = <WholeLayout as Source<W>>::Prepared;
    type Owned = <WholeLayout as Source<W>>::Owned;
    fn owned(&self) -> Self::Owned {
        WholeLayout::new(self.id).owned()
    }
    fn register(
        &self,
        world: &mut W,
        plan: &mut BindingPlan<W>,
    ) -> Self::Prepared {
        WholeLayout::new(self.id).register(world, plan)
    }
}

/// The layout as last sampled: `compiled[group.layout()]`.
impl<M: Model2d> std::ops::Index<LayoutTarget> for CompiledScene<M> {
    type Output = Layout;
    #[track_caller]
    fn index(&self, target: LayoutTarget) -> &Layout {
        &self[target.property()]
    }
}

/// A change of the whole layout is a transition: the layout switches at
/// the change's start, and each node it moves goes from its old box to
/// its new one with the change's timing.
impl<M: Model2d> crate::animate::sealed::Build<M> for LayoutTarget {
    type Value = Layout;
    fn build<A>(
        self,
        change: crate::animation::Change<Layout, A>,
    ) -> Animation<M>
    where
        A: Fn(&Layout) -> Layout + Clone + ThreadSafe,
    {
        Animation::from_step(super::flip::Transition {
            id: self.id,
            change,
        })
    }
}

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
    /// Animating the whole layout (`.to(column)`) is a transition: the
    /// layout switches at the change's start, and every box it moves goes
    /// from where it was to its new place with the change's timing
    /// (FLIP), resizing as it goes. Direction, wrapping and alignment,
    /// which can't blend, animate this way. A transition that starts
    /// while another is moving the same boxes needs `.interrupt()`, and
    /// starts from where they got to. One at the scene's start applies at
    /// once, with nothing before it to move from. `.back()` returns with
    /// a transition back, and [`.children(..)`](Animation::children)
    /// staggers the children's moves.
    ///
    /// An object given no layout has the defaults ([`Layout::new`]): an
    /// item's `grow` can be animated without setting a layout first.
    pub fn layout(self) -> LayoutTarget {
        LayoutTarget { id: self.id.into() }
    }
}

/// Changes of a container's children, animated as layout transitions.
impl<T: Layoutable> Handle<T> {
    /// Put `child` at `index` among this container's children and
    /// activate it there, while the siblings it pushes aside move to their
    /// new places with this step's timing (FLIP, as for
    /// [`.layout().to(..)`](Handle::layout)). `child` must already be
    /// this container's child: add it with `scene.add_to` and
    /// `.active(false)`.
    ///
    /// `child` itself appears as it is: animate its entrance alongside,
    /// as below, where it scales up from nothing.
    ///
    /// The index counts this container's children, inactive ones
    /// included; [`remove`](Handle::remove) puts a child last, so after
    /// removals it counts the children shown, and an index past the end
    /// puts `child` last.
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let row = scene.add(Group::new().flex_row().gap(20.0));
    /// for _ in 0..4 {
    ///     scene.add_to(row, Rectangle::new(90.0, 120.0));
    /// }
    /// let extra = scene.add_to(
    ///     row,
    ///     Rectangle::new(90.0, 120.0).scale(0.0).active(false),
    /// );
    /// scene.compile([
    ///     wait(ms(300)),
    ///     all([row.insert(1, extra), extra.scale().to(1.0)]).over(ms(600)),
    ///     wait(ms(200)),
    ///     row.move_child(extra, 3).over(ms(600)),
    ///     wait(ms(200)),
    ///     all([extra.remove(), extra.scale().to(0.0)]).over(ms(600)),
    /// ]);
    /// ```
    ///
    /// Moves can be staggered with
    /// [`.children(..)`](Animation::children). `.back()` doesn't undo it.
    ///
    /// # Errors
    ///
    /// Compiling reports a `child` that isn't this container's child.
    #[track_caller]
    pub fn insert<C: Node2d, M: Model2d>(
        self,
        index: usize,
        child: Handle<C>,
    ) -> Animation<M> {
        Animation::from_step(super::flip::Structure::Insert {
            container: self.id.into(),
            index,
            child: child.id.into(),
        })
    }

    /// Move `child` to `index` among this container's children (counted
    /// as for [`insert`](Self::insert)): it is drawn in its new place in
    /// the order from the step's start, and every box the change moves
    /// goes there with the step's timing.
    ///
    /// # Errors
    ///
    /// Compiling reports a `child` that isn't this container's child.
    #[track_caller]
    pub fn move_child<C: Node2d, M: Model2d>(
        self,
        child: Handle<C>,
        index: usize,
    ) -> Animation<M> {
        Animation::from_step(super::flip::Structure::Move {
            container: self.id.into(),
            child: child.id.into(),
            index,
        })
    }
}

/// Taking an object out of the scene, animated.
impl<T: Node2d> Handle<T> {
    /// Take this object out of the scene at the end of this step: in a
    /// container it leaves the flow at the step's start and stays where it
    /// was while its siblings close the gap with the step's timing
    /// (Framer's `popLayout`), then it is deactivated, last among its
    /// siblings. Its ID and data stay, so seeking back before the step
    /// restores it, and [`insert`](Handle::insert) brings it back.
    ///
    /// It looks as it is until it goes: animate its exit alongside, with
    /// `all([object.remove(), object.scale().to(0.0)])`. To keep its space
    /// while it exits and close the gap after, chain them instead:
    /// `chain([object.scale().to(0.0), object.remove()])`. See
    /// [`set_active`](Handle::set_active) to take it out instantly.
    /// `.back()` doesn't undo it.
    #[track_caller]
    pub fn remove<M: Model2d>(self) -> Animation<M> {
        Animation::from_step(super::flip::Structure::Remove {
            child: self.id.into(),
        })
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
        absolute: bool => discrete(Layout.absolute);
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

    /// Where `id` is drawn in its parent at `time`, as painting would.
    fn drawn_at(
        compiled: &mut CompiledScene,
        time: std::time::Duration,
        id: impl Into<scenery_2d::NodeId>,
    ) -> (f64, f64) {
        compiled.sample(time);
        let offset = laid_out(compiled)
            .layout_offset(id)
            .expect("in the world");
        // Rounded, to compare without float noise.
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        (round(offset.x), round(offset.y))
    }

    /// A row of two squares 10 apart, which become a column.
    fn row_of_two() -> (Scene, Handle<Group>, [Handle<Rectangle>; 2])
    {
        let mut scene = Scene::new();
        let group = scene.add(Group::new().flex_row().gap(10.0));
        let items = [(); 2].map(|()| {
            scene.add_to(group, Rectangle::new(20.0, 20.0))
        });
        (scene, group, items)
    }

    #[test]
    fn a_whole_layout_moves_each_box_from_where_it_was() {
        let (scene, group, [a, b]) = row_of_two();
        let column = Layout::new().flex_col().gap(10.0);
        let mut compiled = scene.compile([
            wait(s(1)),
            group
                .layout()
                .to(column)
                .over(s(1))
                .ease(motiongfx::prelude::ease::linear),
        ]);
        // The layout switches at once; the boxes start in the row.
        assert_eq!(drawn_at(&mut compiled, s(1), a), (-15.0, 0.0));
        assert_eq!(compiled[group.layout()], column);
        assert_eq!(
            drawn_at(&mut compiled, s(1) * 3 / 2, a),
            (-7.5, 7.5)
        );
        assert_eq!(
            drawn_at(&mut compiled, s(1) * 3 / 2, b),
            (7.5, -7.5)
        );
        assert_eq!(drawn_at(&mut compiled, s(2), a), (0.0, 15.0));
        // Seeking back restores the row.
        assert_eq!(drawn_at(&mut compiled, s(0), b), (15.0, 0.0));
        assert_eq!(
            compiled[group.layout()],
            Layout::new().flex_row().gap(10.0)
        );
    }

    #[test]
    fn an_interrupting_transition_starts_from_the_box_reached() {
        let (scene, group, [a, _]) = row_of_two();
        let row = Layout::new().flex_row().gap(10.0);
        let column = Layout::new().flex_col().gap(10.0);
        let linear = motiongfx::prelude::ease::linear;
        let mut compiled = scene.compile([
            wait(s(1)),
            all([
                group.layout().to(column).over(s(1)).ease(linear),
                chain([
                    wait(s(1) / 2),
                    group
                        .layout()
                        .to(row)
                        .over(s(1))
                        .ease(linear)
                        .interrupt(),
                ]),
            ]),
        ]);
        // Halfway to the column when cut, then back to the row.
        assert_eq!(
            drawn_at(&mut compiled, s(1) * 3 / 2, a),
            (-7.5, 7.5)
        );
        assert_eq!(drawn_at(&mut compiled, s(2), a), (-11.25, 3.75));
        assert_eq!(
            drawn_at(&mut compiled, s(1) * 5 / 2, a),
            (-15.0, 0.0)
        );
    }

    #[test]
    fn a_transition_at_the_start_applies_at_once() {
        let (scene, group, [a, _]) = row_of_two();
        let column = Layout::new().flex_col().gap(10.0);
        let mut compiled =
            scene.compile([group.layout().to(column).over(s(1))]);
        assert_eq!(drawn_at(&mut compiled, s(0), a), (0.0, 15.0));
        assert_eq!(drawn_at(&mut compiled, s(1) / 2, a), (0.0, 15.0));
    }

    #[test]
    fn a_box_that_grows_starts_at_its_old_size() {
        let mut scene = Scene::new();
        let bar = scene.add(Rectangle::new(100.0, 20.0).flex_row());
        let item = scene.add_to(bar, Rectangle::new(20.0, 20.0));
        let mut compiled = scene.compile([
            wait(s(1)),
            item.layout()
                .to(Layout::new().grow(1.0))
                .over(s(1))
                .ease(motiongfx::prelude::ease::linear),
        ]);
        let drawn_width = |compiled: &mut CompiledScene, time| {
            compiled.sample(time);
            let world = laid_out(compiled);
            let used = world.laid_out_size(item).expect("laid out");
            world.layout_shift(item).expect("there").size(used).width
        };
        assert_eq!(drawn_width(&mut compiled, s(1)), 20.0);
        assert_eq!(drawn_width(&mut compiled, s(1) * 3 / 2), 60.0);
        assert_eq!(drawn_width(&mut compiled, s(2)), 100.0);
    }

    #[test]
    fn a_transition_returns_with_back() {
        let (scene, group, [a, _]) = row_of_two();
        let column = Layout::new().flex_col().gap(10.0);
        let linear = motiongfx::prelude::ease::linear;
        let mut compiled = scene.compile([
            wait(s(1)),
            group
                .layout()
                .to(column)
                .over(s(1))
                .ease(linear)
                .back()
                .over(s(1))
                .ease(linear),
        ]);
        assert_eq!(drawn_at(&mut compiled, s(2), a), (0.0, 15.0));
        assert_eq!(
            compiled[group.layout()].direction,
            Some(Direction::Row)
        );
        assert_eq!(drawn_at(&mut compiled, s(5) / 2, a), (-7.5, 7.5));
        assert_eq!(drawn_at(&mut compiled, s(3), a), (-15.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(3) / 2, a), (-7.5, 7.5));
    }

    #[test]
    fn a_layout_value_returns_with_back() {
        let (scene, _, [a, b]) = row_of_two();
        let mut compiled = scene.compile([a
            .layout()
            .grow()
            .to(2.0)
            .over(s(1))
            .back()
            .over(s(1))]);
        compiled.sample(s(1));
        assert_eq!(compiled[a.layout().grow()], 2.0);
        assert_eq!(drawn_at(&mut compiled, s(2), b), (15.0, 0.0));
        assert_eq!(compiled[a.layout().grow()], 0.0);
    }

    #[test]
    fn children_hands_each_childs_move_to_a_combinator() {
        let column = Layout::new().flex_col().gap(10.0);
        let linear = motiongfx::prelude::ease::linear;
        let staggered = |arrange: fn(_) -> _| {
            let (scene, group, items) = row_of_two();
            let compiled = scene.compile([
                wait(s(1)),
                group
                    .layout()
                    .to(column)
                    .over(s(1))
                    .ease(linear)
                    .children(arrange),
            ]);
            (compiled, items)
        };
        // Half a second apart: the second waits in its old box.
        let (mut compiled, [a, b]) =
            staggered(|moves| flow(s(1) / 2, moves));
        assert_eq!(drawn_at(&mut compiled, s(3) / 2, a), (-7.5, 7.5));
        // Waiting in its old box until its move starts, seeking either
        // way.
        assert_eq!(drawn_at(&mut compiled, s(5) / 4, b), (15.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(2), b), (7.5, -7.5));
        assert_eq!(drawn_at(&mut compiled, s(5) / 4, b), (15.0, 0.0));
        // One after another.
        let (mut compiled, [a, b]) = staggered(chain);
        assert_eq!(drawn_at(&mut compiled, s(7) / 4, b), (15.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(5) / 2, a), (0.0, 15.0));
        assert_eq!(drawn_at(&mut compiled, s(5) / 2, b), (7.5, -7.5));
        assert_eq!(compiled.duration(), s(3));
    }

    #[test]
    fn a_waiting_child_stays_put_while_layout_changes() {
        let (scene, group, [a, b]) = row_of_two();
        let column = Layout::new().flex_col().gap(10.0);
        let linear = motiongfx::prelude::ease::linear;
        let mut compiled = scene.compile([
            wait(s(1)),
            all([
                group
                    .layout()
                    .to(column)
                    .over(s(1))
                    .ease(linear)
                    .children(|moves| flow(s(1) / 2, moves)),
                // Widening `a` widens the column, which moves `b`'s place.
                a.width().to(60.0).over(s(2)).ease(linear),
            ]),
        ]);
        // Pinned in its old box until its move starts, with no jump then.
        assert_eq!(drawn_at(&mut compiled, s(5) / 4, b), (15.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(3) / 2, b), (15.0, 0.0));
        let just_after =
            s(3) / 2 + std::time::Duration::from_millis(1);
        let (x, y) = drawn_at(&mut compiled, just_after, b);
        assert!(
            (x - 15.0).abs() < 0.1 && y.abs() < 0.1,
            "({x}, {y})"
        );
        // In its place at the end, wherever the place has gone.
        compiled.sample(s(3));
        let world = laid_out(&compiled);
        assert_eq!(
            world.layout_shift(b),
            Some(&scenery_2d::LayoutShift::NONE)
        );
    }

    /// [`row_of_two`] with a third square, inactive, after them.
    fn row_with_extra()
    -> (Scene, Handle<Group>, [Handle<Rectangle>; 3]) {
        let (mut scene, group, [a, b]) = row_of_two();
        let extra = scene
            .add_to(group, Rectangle::new(20.0, 20.0).active(false));
        (scene, group, [a, b, extra])
    }

    #[test]
    fn insert_makes_room_and_activates_the_child() {
        let (scene, group, [a, b, extra]) = row_with_extra();
        let linear = motiongfx::prelude::ease::linear;
        let mut compiled = scene.compile([
            wait(s(1)),
            group.insert(1, extra).over(s(1)).ease(linear),
        ]);
        assert_eq!(
            drawn_at(&mut compiled, s(1) / 2, a),
            (-15.0, 0.0)
        );
        assert!(!compiled[extra.active()]);
        // Halfway: the row parts, and the child is in its place from the
        // start, as it is.
        assert_eq!(
            drawn_at(&mut compiled, s(3) / 2, a),
            (-22.5, 0.0)
        );
        assert_eq!(drawn_at(&mut compiled, s(3) / 2, b), (22.5, 0.0));
        assert_eq!(
            drawn_at(&mut compiled, s(3) / 2, extra),
            (0.0, 0.0)
        );
        assert!(compiled[extra.active()]);
        assert_eq!(compiled[extra.scale()], 1.0);
        assert_eq!(drawn_at(&mut compiled, s(2), b), (30.0, 0.0));
        // Seeking back takes it out again.
        assert_eq!(drawn_at(&mut compiled, s(0), b), (15.0, 0.0));
        assert!(!compiled[extra.active()]);
    }

    #[test]
    fn move_child_moves_the_boxes_to_the_new_order() {
        let (scene, group, [a, b]) = row_of_two();
        let linear = motiongfx::prelude::ease::linear;
        let mut compiled = scene.compile([
            wait(s(1)),
            group.move_child(a, 1).over(s(1)).ease(linear),
        ]);
        assert_eq!(drawn_at(&mut compiled, s(3) / 2, a), (0.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(2), a), (15.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(2), b), (-15.0, 0.0));
        let order = |compiled: &CompiledScene| {
            laid_out(compiled).children(group).collect::<Vec<_>>()
        };
        assert_eq!(order(&compiled), [b.id().into(), a.id().into()]);
        compiled.sample(s(0));
        assert_eq!(order(&compiled), [a.id().into(), b.id().into()]);
    }

    #[test]
    fn remove_holds_the_child_while_its_siblings_close_up() {
        let (scene, group, [a, b, extra]) = row_with_extra();
        let linear = motiongfx::prelude::ease::linear;
        let mut compiled = scene.compile([
            group.insert(0, extra).over(s(0)),
            wait(s(1)),
            extra.remove().over(s(1)).ease(linear),
            group.insert(2, extra).over(s(1)).ease(linear),
        ]);
        assert_eq!(
            drawn_at(&mut compiled, s(1), extra),
            (-30.0, 0.0)
        );
        // Out of the flow: held in its box, as it is, while `a` and `b`
        // close up.
        assert_eq!(
            drawn_at(&mut compiled, s(3) / 2, extra),
            (-30.0, 0.0)
        );
        assert_eq!(compiled[extra.scale()], 1.0);
        assert_eq!(drawn_at(&mut compiled, s(3) / 2, a), (-7.5, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(3) / 2, b), (22.5, 0.0));
        // Gone at the end, and back where it is inserted again.
        compiled.sample(s(2) - std::time::Duration::from_nanos(1));
        assert!(compiled[extra.active()]);
        assert_eq!(drawn_at(&mut compiled, s(3), extra), (30.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(3), a), (-30.0, 0.0));
    }

    #[test]
    fn a_removal_waits_for_its_step_to_end() {
        // Outside a layout too.
        let mut scene = Scene::new();
        let dot = scene.add(Rectangle::new(20.0, 20.0));
        let mut compiled = scene.compile([dot.remove().over(s(1))]);
        compiled.sample(s(1) / 2);
        assert!(compiled[dot.active()]);
        compiled.sample(s(1));
        assert!(!compiled[dot.active()]);
        // Chained after an exit, it keeps its space until the exit ends.
        let (scene, _, [a, b]) = row_of_two();
        let mut compiled = scene.compile([chain([
            a.scale().to(0.0).over(s(1)),
            a.remove().over(s(1)),
        ])]);
        assert_eq!(drawn_at(&mut compiled, s(1) / 2, b), (15.0, 0.0));
        assert_eq!(drawn_at(&mut compiled, s(2), b), (0.0, 0.0));
        assert!(!compiled[a.active()]);
    }

    #[test]
    fn inserting_a_node_from_elsewhere_is_reported() {
        let (mut scene, group, _) = row_of_two();
        let stray = scene.add(Rectangle::new(20.0, 20.0));
        let Err(error) = scene.try_compile([group.insert(0, stray)])
        else {
            panic!("not the group's child");
        };
        assert!(
            error.to_string().contains("isn't a child"),
            "{error}"
        );
    }

    #[test]
    fn overlapping_transitions_are_reported_once() {
        let (scene, group, _) = row_of_two();
        let column = Layout::new().flex_col();
        let row = Layout::new().flex_row();
        let Err(error) = scene.try_compile([
            wait(s(1)),
            all([
                group.layout().to(column).over(s(1)),
                chain([
                    wait(s(1) / 2),
                    group.layout().to(row).over(s(1)),
                ]),
            ]),
        ]) else {
            panic!("the transitions overlap");
        };
        let message = error.to_string();
        assert_eq!(
            message.matches("overlaps").count(),
            1,
            "{message}"
        );
        assert!(message.contains("`layout`"), "{message}");
    }

    #[test]
    fn children_without_a_transition_is_reported() {
        let (scene, group, _) = row_of_two();
        let result = scene.try_compile([group
            .layout()
            .gap()
            .to(20.0)
            .children(all)]);
        assert!(result.is_err());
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
