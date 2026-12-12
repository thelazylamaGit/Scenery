//! [`Painter`]: sends a world's objects to a [`Sink`] in drawing order.
//!
//! The walk is here; how each kind becomes sink items is in `shapes`
//! (rectangles, circles, triangles, chevrons), `line` (lines and their
//! tips) and `path`, and how clips open and close around them in `clips`.

mod clips;
mod line;
mod path;
mod shapes;
mod text;
mod tip;

use scenery_render::{Sink, View};

use crate::World;
use crate::kinds::Draws;
use clips::Clips;
use path::TrimmedPath;
use shapes::Outline;

/// Paints a [`World`] into any [`Sink`]. Keep one per view and reuse it:
/// it keeps triangle and chevron outlines and trimmed paths between
/// frames, rebuilding one only when its object's shape changes.
///
/// # Examples
///
/// ```
/// use scenery_2d::{Circle, Painter, World};
/// use scenery_render::{DisplayList, View};
/// use kurbo::Size;
///
/// let mut world = World::new();
/// world.add(Circle::new(12.0));
/// world.update();
/// let size = Size::new(800.0, 600.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// Painter::default().paint(&world, view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug, Default)]
pub struct Painter {
    /// Per triangle row: its outline. Each is checked against its
    /// triangle's shape before use, so a row that now holds another
    /// triangle, or a reshaped one, is rebuilt.
    triangles: Vec<Option<Outline>>,
    /// Per chevron row: its outline, checked the same way.
    chevrons: Vec<Option<Outline>>,
    /// Per line row: its tips' outlines, start and end.
    line_tips: Vec<[Option<Outline>; 2]>,
    /// Per path row: its trimmed geometry, checked the same way.
    paths: Vec<Option<TrimmedPath>>,
    clips: Clips,
}

impl Painter {
    /// Sends `world` to `sink` in drawing order, after whatever `sink`
    /// already holds.
    ///
    /// # Panics
    ///
    /// If the world changed since its last [`World::update`], or holds an
    /// invalid shape: an active camera scaled to zero or less, a triangle or
    /// chevron angle outside 0 to pi, or a dash pattern with no positive
    /// length.
    #[track_caller]
    pub fn paint(
        &mut self,
        world: &World,
        view: View,
        sink: &mut impl Sink,
    ) {
        assert!(
            world.is_current(),
            "call World::update after changing the world and before painting it"
        );
        let screen = view.screen_transform(world.view_transform());
        let kinds = world.kinds();
        self.triangles.resize_with(kinds.triangles.len(), || None);
        self.chevrons.resize_with(kinds.chevrons.len(), || None);
        self.line_tips
            .resize_with(kinds.lines.len(), Default::default);
        self.paths.resize_with(kinds.paths.len(), || None);
        self.clips.start(world);
        for object in world.drawn() {
            self.clips.reach(object.position, screen, sink);
            // `screen * parent` only below a parent: a root keeps `screen`
            // itself, so its frame matches one painted without a hierarchy
            // to the last bit.
            let base = object
                .parent
                .map_or(screen, |parent| screen * *parent);
            let local = object.local;
            let opacity = object.opacity;
            match object.draws {
                // Groups and cameras aren't in `drawn`.
                Draws::Nothing | Draws::Camera => {}
                Draws::Rectangle(at) => shapes::rectangle(
                    sink,
                    kinds.rectangles.get(at),
                    base,
                    local,
                    opacity,
                    object.gradient,
                ),
                // `update` composed these objects' transforms already.
                Draws::Circle(at) => shapes::circle(
                    sink,
                    kinds.circles.get(at),
                    screen * *object.world,
                    opacity,
                    object.gradient,
                ),
                Draws::Triangle(at) => shapes::triangle(
                    sink,
                    &mut self.triangles[at as usize],
                    kinds.triangles.get(at),
                    screen * *object.world,
                    opacity,
                    object.gradient,
                ),
                Draws::Chevron(at) => shapes::chevron(
                    sink,
                    &mut self.chevrons[at as usize],
                    kinds.chevrons.get(at),
                    screen * *object.world,
                    opacity,
                ),
                Draws::Path(at) => path::path(
                    sink,
                    &mut self.paths[at as usize],
                    kinds.paths.get(at),
                    path::frame(base, local),
                    opacity,
                    object.gradient,
                ),
                Draws::Line(at) => line::line(
                    sink,
                    &mut self.line_tips[at as usize],
                    kinds.lines.get(at),
                    base,
                    local,
                    opacity,
                ),
                Draws::Text(at) => text::text(
                    sink,
                    kinds.texts.get(at),
                    base,
                    local,
                    opacity,
                ),
            }
        }
        self.clips.finish(sink);
    }
}

#[cfg(test)]
mod tests;
