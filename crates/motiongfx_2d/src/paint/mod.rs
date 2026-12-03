//! [`Painter`]: sends a sampled [`Canvas`] to a [`scenery_render::Sink`].

mod outline;
mod path_cache;
#[cfg(test)]
mod tests;
mod text_cache;
mod triangle_cache;

use kurbo::{Affine, Point};
use scenery_render::{Paint, Sink, StrokePaint, View};

use crate::{
    Canvas, Chevron, Circle, DrawObject, EndpointTip, Geometry, Line,
    Model2d, Rectangle, Triangle,
};
use outline::Outline;
use path_cache::PathGeometry;
use text_cache::TextLayout;
use triangle_cache::CachedTriangle;

/// Paints sampled 2D scenes into any [`Sink`]. Keep one per view and reuse
/// it: it caches visible path ranges, text layout and rounded triangles
/// between frames, rebuilding an entry only when its object changes.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::s;
/// use motiongfx_2d::prelude::*;
/// use motiongfx_2d::Painter;
/// use scenery_render::View;
/// use scenery_render_vello::Recorder;
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(12.0));
/// let mut animation = scene.compile([dot.position_x().to(100.0)]);
/// let size = Size::new(800.0, 600.0);
/// let view = View {
///     viewport: size,
///     canvas: size,
///     scale_factor: 1.0,
/// };
/// let mut painter = Painter::default();
/// let mut frame = vello::Scene::new();
/// animation.sample(s(1));
/// painter.paint(&animation, view, &mut Recorder::new(&mut frame));
/// assert_eq!(frame.encoding().n_paths, 1);
/// ```
#[derive(Default)]
pub struct Painter {
    text_fonts: Option<scenery_text::FontSystem>,
    pub(crate) path_geometry: Vec<PathGeometry>,
    pub(crate) text_layouts: Vec<TextLayout>,
    pub(crate) triangle_geometry: Vec<CachedTriangle>,
}

impl std::fmt::Debug for Painter {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Painter")
            .field("paths", &self.path_geometry.len())
            .field("texts", &self.text_layouts.len())
            .field("triangles", &self.triangle_geometry.len())
            .finish_non_exhaustive()
    }
}

impl Painter {
    /// The fonts text is shaped with (Fira Sans is built in). Register your
    /// own fonts here before painting text that uses them.
    pub fn fonts_mut(&mut self) -> &mut scenery_text::FontSystem {
        self.text_fonts.get_or_insert_with(Default::default)
    }

    /// Sends `animation`, as last sampled, to `sink` in paint order, after
    /// whatever `sink` already holds.
    pub fn paint<M: Model2d>(
        &mut self,
        animation: &scenery_motiongfx::CompiledScene<M>,
        view: View,
        sink: &mut impl Sink,
    ) {
        self.paint_canvas(animation.model().canvas(), view, sink);
    }

    /// Like [`paint`](Self::paint), from the 2D objects directly.
    pub fn paint_canvas(
        &mut self,
        graphics: &Canvas,
        view: View,
        sink: &mut impl Sink,
    ) {
        let screen =
            view.screen_transform(graphics.camera_transform());
        self.sync_caches(graphics);
        for object in graphics.draw_order() {
            match *object {
                DrawObject::Line(id) => line(
                    sink,
                    &graphics.lines()[id.index()],
                    screen,
                    graphics,
                    &self.triangle_geometry,
                ),
                DrawObject::Triangle(id) => triangle(
                    sink,
                    &graphics.triangles()[id.index()],
                    screen,
                    1.0,
                    self.triangle_geometry[id.index()].geometry,
                ),
                DrawObject::Chevron(id) => {
                    let object = &graphics.chevrons()[id.index()];
                    chevron(
                        sink,
                        object,
                        screen,
                        1.0,
                        object.geometry(),
                    );
                }
                DrawObject::Circle(id) => {
                    let object = &graphics.circles()[id.index()];
                    let parent =
                        graphics.circle_parent_transform(object);
                    circle(sink, object, screen * parent, 1.0);
                }
                DrawObject::Rectangle(id) => {
                    rectangle(
                        sink,
                        &graphics.rectangles()[id.index()],
                        screen,
                    );
                }
                DrawObject::Path(id) => self.path_geometry
                    [id.index()]
                .paint(&graphics.paths()[id.index()], sink, screen),
                DrawObject::Text(id) => {
                    let text = &graphics.texts()[id.index()];
                    self.text_layouts[id.index()].paint(
                        text,
                        sink,
                        screen * graphics.text_parent_transform(text),
                        &mut self.text_fonts,
                        graphics.text_selections(),
                    );
                }
            }
        }
    }

    /// Gives every path, text and triangle a cache entry, dropping entries
    /// for objects that no longer exist, and refreshes triangle outlines.
    fn sync_caches(&mut self, graphics: &Canvas) {
        self.path_geometry.truncate(graphics.paths().len());
        for path in &graphics.paths()[self.path_geometry.len()..] {
            self.path_geometry.push(PathGeometry::new(path));
        }
        self.text_layouts
            .resize_with(graphics.texts().len(), TextLayout::default);
        self.triangle_geometry.truncate(graphics.triangles().len());
        for triangle in
            &graphics.triangles()[self.triangle_geometry.len()..]
        {
            self.triangle_geometry
                .push(CachedTriangle::new(triangle));
        }
        for (triangle, cache) in graphics
            .triangles()
            .iter()
            .zip(&mut self.triangle_geometry)
        {
            cache.update(triangle);
        }
    }
}

/// Borrows an object's outline, if it has one, as a stroke paint.
fn stroke_paint(
    outline: &Option<(kurbo::Stroke, crate::Color)>,
) -> Option<StrokePaint<'_>> {
    outline.as_ref().map(|(style, color)| StrokePaint {
        style,
        color: *color,
    })
}

fn rectangle(
    sink: &mut impl Sink,
    rectangle: &Rectangle,
    screen: Affine,
) {
    let opacity = rectangle.opacity.clamp(0.0, 1.0) as f32;
    if opacity == 0.0 {
        return;
    }
    let fill = rectangle.fill;
    let outline = rectangle.outline(opacity);
    let shape = rectangle.local_rect().to_rounded_rect(
        rectangle.radius * rectangle.transform.scale.abs(),
    );
    sink.rect(
        screen * rectangle.transform(),
        shape,
        Paint {
            fill: Some(fill.with_alpha(fill.components[3] * opacity)),
            stroke: stroke_paint(&outline),
        },
    );
}

fn circle(
    sink: &mut impl Sink,
    circle: &Circle,
    parent_transform: Affine,
    inherited_opacity: f32,
) {
    let opacity =
        circle.opacity.clamp(0.0, 1.0) as f32 * inherited_opacity;
    let transform = parent_transform * circle.transform();
    if opacity == 0.0
        || circle.radius <= 0.0
        || transform.determinant() == 0.0
    {
        return;
    }
    let outline = circle.outline(opacity);
    let paint = Paint {
        fill: (circle.fill.components[3] > 0.0).then(|| {
            circle
                .fill
                .with_alpha(circle.fill.components[3] * opacity)
        }),
        stroke: stroke_paint(&outline),
    };
    if !paint.is_empty() {
        let shape = kurbo::Circle::new(Point::ZERO, circle.radius);
        sink.circle(transform, shape, paint);
    }
}

fn line(
    sink: &mut impl Sink,
    line: &Line,
    screen: Affine,
    graphics: &Canvas,
    triangle_geometry: &[CachedTriangle],
) {
    let opacity = line.opacity.clamp(0.0, 1.0) as f32;
    if opacity <= 0.0 || line.reveal <= 0.0 {
        return;
    }
    let Some(layout) = line.layout(graphics, |id| {
        triangle_geometry[id.index()].geometry
    }) else {
        return;
    };
    if let Some((start, end)) = layout.shaft
        && let Some((style, color)) = line.outline(opacity)
    {
        sink.segment(
            screen,
            kurbo::Line::new((start.x, -start.y), (end.x, -end.y)),
            StrokePaint {
                style: &style,
                color,
            },
        );
    }
    for placement in layout.tips.into_iter().flatten() {
        let frame = screen
            * Affine::translate((
                placement.position.x,
                -placement.position.y,
            ))
            * Affine::rotate(-placement.rotation)
            * Affine::scale(placement.scale);
        match placement.tip {
            EndpointTip::Circle(id) => {
                circle(
                    sink,
                    &graphics.circles()[id.index()],
                    frame,
                    opacity,
                );
            }
            EndpointTip::Triangle(id) => triangle(
                sink,
                &graphics.triangles()[id.index()],
                frame,
                opacity,
                triangle_geometry[id.index()].geometry,
            ),
            EndpointTip::Chevron(id) => {
                let object = &graphics.chevrons()[id.index()];
                chevron(
                    sink,
                    object,
                    frame,
                    opacity,
                    object.geometry(),
                );
            }
        }
    }
}

/// The transform and opacity a pointed shape draws with, or `None` if it
/// would draw nothing.
fn wedge_frame(
    size: f64,
    opacity: f64,
    inherited_opacity: f32,
    transform: Affine,
) -> Option<(Affine, f32)> {
    let opacity = opacity.clamp(0.0, 1.0) as f32 * inherited_opacity;
    (size > 0.0 && opacity > 0.0 && transform.determinant() != 0.0)
        .then_some((transform, opacity))
}

fn triangle(
    sink: &mut impl Sink,
    triangle: &Triangle,
    parent_transform: Affine,
    inherited_opacity: f32,
    geometry: Geometry,
) {
    let Some((transform, opacity)) = wedge_frame(
        triangle.size,
        triangle.opacity,
        inherited_opacity,
        parent_transform * triangle.transform(),
    ) else {
        return;
    };
    let outline = triangle.outline(opacity);
    let paint = Paint {
        fill: (triangle.fill.components[3] > 0.0).then(|| {
            triangle
                .fill
                .with_alpha(triangle.fill.components[3] * opacity)
        }),
        stroke: stroke_paint(&outline),
    };
    if !paint.is_empty() {
        sink.outline(transform, geometry.canvas().elements(), paint);
    }
}

fn chevron(
    sink: &mut impl Sink,
    chevron: &Chevron,
    parent_transform: Affine,
    inherited_opacity: f32,
    geometry: Geometry,
) {
    let Some((transform, opacity)) = wedge_frame(
        chevron.size,
        chevron.opacity,
        inherited_opacity,
        parent_transform * chevron.transform(),
    ) else {
        return;
    };
    if let Some((style, color)) = chevron.outline(opacity) {
        sink.outline(
            transform,
            geometry.canvas().elements(),
            Paint {
                fill: None,
                stroke: Some(StrokePaint {
                    style: &style,
                    color,
                }),
            },
        );
    }
}
