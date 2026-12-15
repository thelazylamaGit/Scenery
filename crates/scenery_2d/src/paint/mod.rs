//! [`Painter`]: sends a world's objects to a [`Sink`] in drawing order.
//!
//! The walk is here; how each kind becomes sink items is in `shapes`
//! (rectangles, circles, triangles, chevrons), `line` (lines and their
//! tips) and `path`, and how clips open and close around them in `clips`.

mod clips;
mod fixed;
mod line;
mod path;
mod shapes;
mod text;
mod tip;

use scenery_render::{Sink, View};

use crate::World;
use crate::kinds::{Draws, Kinds};
use crate::world::Drawn;
use clips::Clips;
use fixed::{FixedScratch, FixedStrokes};
use kurbo::Affine;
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
    fixed: FixedScratch,
    /// Scratch for the stretches of the drawing order with fixed strokes.
    fixed_spans: Vec<core::ops::Range<usize>>,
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
        // Canvas units to pixels, without the camera: fixed strokes are
        // as wide as an unscaled object's.
        let units =
            view.screen_transform(Affine::IDENTITY).as_coeffs()[0];
        let kinds = world.kinds();
        self.triangles.resize_with(kinds.triangles.len(), || None);
        self.chevrons.resize_with(kinds.chevrons.len(), || None);
        self.line_tips
            .resize_with(kinds.lines.len(), Default::default);
        self.paths.resize_with(kinds.paths.len(), || None);
        self.clips.start(world);
        let mut spans = std::mem::take(&mut self.fixed_spans);
        world.fixed_spans(&mut spans);
        // Where the fixed stretch the walk is in ends, and where the next
        // starts: spans nest or don't meet, so the furthest end covers.
        let (mut fixed_until, mut next) = (0, 0);
        let mut next_start =
            spans.first().map_or(usize::MAX, |s| s.start);
        for object in world.drawn() {
            self.clips.reach(object.position, screen, sink);
            if object.position >= next_start {
                while let Some(span) = spans.get(next)
                    && span.start <= object.position
                {
                    fixed_until = fixed_until.max(span.end);
                    next += 1;
                }
                next_start =
                    spans.get(next).map_or(usize::MAX, |s| s.start);
            }
            if object.position < fixed_until {
                let mut scratch = std::mem::take(&mut self.fixed);
                let mut fixed =
                    FixedStrokes::new(sink, &mut scratch, units);
                self.draw(kinds, &object, screen, &mut fixed);
                self.fixed = scratch;
            } else {
                self.draw(kinds, &object, screen, sink);
            }
        }
        self.fixed_spans = spans;
        self.clips.finish(sink);
    }

    /// Sends one object to `sink`.
    #[inline(always)]
    fn draw(
        &mut self,
        kinds: &Kinds,
        object: &Drawn<'_>,
        screen: Affine,
        sink: &mut impl Sink,
    ) {
        // `screen * parent` only below a parent: a root keeps `screen`
        // itself, so its frame matches one painted without a hierarchy
        // to the last bit.
        let base =
            object.parent.map_or(screen, |parent| screen * *parent);
        let local = object.local;
        // Layout's offset adds to the position, as `update` adds it.
        #[cfg(feature = "layout")]
        let placed;
        #[cfg(feature = "layout")]
        let local = if object.offset == kurbo::Vec2::ZERO {
            local
        } else {
            placed = crate::Transform {
                position: local.position + object.offset,
                ..*local
            };
            &placed
        };
        let opacity = object.opacity;
        match object.draws {
            // Groups and cameras aren't in `drawn`.
            Draws::Nothing | Draws::Camera => {}
            Draws::Rectangle(at) => shapes::rectangle(
                sink,
                &laid_out(kinds.rectangles.get(at), object),
                base,
                local,
                opacity,
                object.gradient,
                object.shadows,
            ),
            // `update` composed these objects' transforms already.
            Draws::Circle(at) => shapes::circle(
                sink,
                &laid_out(kinds.circles.get(at), object),
                screen * *object.world,
                opacity,
                object.gradient,
                object.shadows,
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
}

/// A shape at the size layout gave it, borrowed as it is when layout
/// didn't resize it.
#[cfg(feature = "layout")]
#[inline(always)]
fn laid_out<'a, T: Resized>(
    shape: &'a T,
    object: &Drawn<'_>,
) -> std::borrow::Cow<'a, T> {
    use std::borrow::Cow;
    match object.size {
        Some(size) if !shape.has_size(size) => {
            Cow::Owned(shape.resized(size))
        }
        _ => Cow::Borrowed(shape),
    }
}

/// Without layout, every shape is drawn as written.
#[cfg(not(feature = "layout"))]
#[inline(always)]
fn laid_out<'a, T: Clone>(
    shape: &'a T,
    _: &Drawn<'_>,
) -> std::borrow::Cow<'a, T> {
    std::borrow::Cow::Borrowed(shape)
}

/// A shape layout can resize.
#[cfg(feature = "layout")]
trait Resized: Clone {
    fn has_size(&self, size: kurbo::Size) -> bool;
    fn resized(&self, size: kurbo::Size) -> Self;
}

#[cfg(feature = "layout")]
impl Resized for crate::Rectangle {
    fn has_size(&self, size: kurbo::Size) -> bool {
        self.size == size
    }
    fn resized(&self, size: kurbo::Size) -> Self {
        Self {
            size,
            ..self.clone()
        }
    }
}

/// A circle fits the smaller side of its box.
#[cfg(feature = "layout")]
impl Resized for crate::Circle {
    fn has_size(&self, size: kurbo::Size) -> bool {
        self.radius * 2.0 == size.width.min(size.height)
    }
    fn resized(&self, size: kurbo::Size) -> Self {
        Self {
            radius: size.width.min(size.height) / 2.0,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests;
