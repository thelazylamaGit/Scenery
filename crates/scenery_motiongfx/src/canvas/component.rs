//! Reusable object construction with an explicit root node.
use super::{Handle, Model2d, Node2d, Object, Point};
use crate::{Input, Scene};
use scenery_2d::{Insert, NodeId};

/// A reusable description whose placement setters apply to its root node.
///
/// Construct one with [`component`], then pass it to `scene.add` or
/// `scene.add_to`. Adding returns the closure's output, usually a struct
/// retaining the handles needed for animation.
pub trait Component<M: Model2d = scenery_2d::World>:
    Insert<Scene<M>> + Sized
{
    /// The node kind used as this component's root.
    type Root: Node2d;

    /// Update the owned root description, retaining the component's other parts.
    ///
    /// Implementors move their root into `update`, store its result, and return
    /// themselves. This supplies the shared placement setters without cloning
    /// the root or creating a temporary replacement.
    fn map_root(
        self,
        update: impl FnOnce(
            Object<Self::Root, M>,
        ) -> Object<Self::Root, M>,
    ) -> Self;

    /// Set the root's position in its parent's frame, from a value or source.
    fn position(self, value: impl Into<Input<M, Point>>) -> Self {
        self.map_root(|root| root.position(value))
    }
    /// Set the root's uniform scale, from a value or source.
    fn scale(self, value: impl Into<Input<M, f64>>) -> Self {
        self.map_root(|root| root.scale(value))
    }
    /// Set the root's counterclockwise rotation in radians, from a value or source.
    fn rotation(self, value: impl Into<Input<M, f64>>) -> Self {
        self.map_root(|root| root.rotation(value))
    }
    /// Set the root's opacity, multiplied into its children, from a value or source.
    fn opacity(self, value: impl Into<Input<M, f64>>) -> Self {
        self.map_root(|root| root.opacity(value))
    }
}

/// Describe a component by its root and a closure that adds its parts.
///
/// `build` runs when the component is added. Its `scene.add(..)` calls add
/// under the root; `scene.add_to(..)` chooses another parent explicitly.
/// Use a shape as the root, or [`super::Group`] when the parts are siblings.
/// The closure returns the value that adding this component returns.
///
/// # Examples
///
/// ```
/// use scenery_motiongfx::canvas::prelude::*;
///
/// struct Badge {
///     root: Handle<Group>,
///     label: Handle<Text>,
/// }
/// impl Badge {
///     fn new() -> impl Component<Output = Self> {
///         component(Group::new(), |scene, root| {
///             let label = scene.add(Text::new("Ready"));
///             Self { root, label }
///         })
///     }
/// }
/// let mut scene = Scene::new();
/// let badge = scene.add(Badge::new().position((100.0, 20.0)));
/// let compiled = scene.compile([badge.label.opacity().to(0.0)]);
/// assert_eq!(compiled[badge.root.position()], Point::new(100.0, 20.0));
/// ```
pub fn component<T, M, F, O>(
    root: Object<T, M>,
    build: F,
) -> ComponentDefinition<T, F, M>
where
    T: Node2d,
    M: Model2d,
    F: FnOnce(&mut ComponentScene<'_, M>, Handle<T>) -> O,
{
    ComponentDefinition { root, build }
}

/// A component's root description and construction closure, before insertion.
///
/// Created by [`component`]. Cloning clones the root and closure; inserting
/// each copy constructs independent nodes. No allocation is added for the
/// closure itself.
#[must_use = "a component is only built when added to a scene"]
pub struct ComponentDefinition<
    T: Node2d,
    F,
    M: Model2d = scenery_2d::World,
> {
    root: Object<T, M>,
    build: F,
}

impl<T: Node2d, F: Clone, M: Model2d> Clone
    for ComponentDefinition<T, F, M>
{
    fn clone(&self) -> Self {
        Self {
            root: self.root.clone(),
            build: self.build.clone(),
        }
    }
}

impl<T: Node2d, F, M: Model2d> std::fmt::Debug
    for ComponentDefinition<T, F, M>
{
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("ComponentDefinition")
            .finish_non_exhaustive()
    }
}

impl<T, M, F, O> Insert<Scene<M>> for ComponentDefinition<T, F, M>
where
    T: Node2d,
    M: Model2d,
    F: FnOnce(&mut ComponentScene<'_, M>, Handle<T>) -> O,
{
    type Output = O;

    #[track_caller]
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> O {
        let root = self.root.insert(scene, parent);
        (self.build)(
            &mut ComponentScene {
                scene,
                root: root.into(),
            },
            root,
        )
    }
}

impl<T, M, F, O> Component<M> for ComponentDefinition<T, F, M>
where
    T: Node2d,
    M: Model2d,
    F: FnOnce(&mut ComponentScene<'_, M>, Handle<T>) -> O,
{
    type Root = T;

    fn map_root(
        mut self,
        update: impl FnOnce(Object<T, M>) -> Object<T, M>,
    ) -> Self {
        self.root = update(self.root);
        self
    }
}

/// A component's construction context: new parts are children of its root.
///
/// Nested components receive their own context. This context borrows the
/// surrounding scene; it creates no separate world or timeline.
pub struct ComponentScene<'a, M: Model2d = scenery_2d::World> {
    scene: &'a mut Scene<M>,
    root: NodeId,
}

impl<M: Model2d> std::fmt::Debug for ComponentScene<'_, M> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("ComponentScene")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl<M: Model2d> ComponentScene<'_, M> {
    /// Add one part, an array or a tuple under the component's root.
    #[track_caller]
    pub fn add<T: Insert<Scene<M>>>(
        &mut self,
        object: T,
    ) -> T::Output {
        object.insert(self.scene, Some(self.root))
    }

    /// Add one part, an array or a tuple under an explicit parent.
    ///
    /// # Panics
    ///
    /// If `parent` is not in this scene.
    #[track_caller]
    pub fn add_to<T: Insert<Scene<M>>>(
        &mut self,
        parent: impl Into<NodeId>,
        object: T,
    ) -> T::Output {
        self.scene.add_to(parent, object)
    }
}
