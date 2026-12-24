//! Presenting on the CPU, with no GPU at all: frames are drawn with
//! `vello_cpu` and handed to the window through softbuffer.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kurbo::Rect;
use peniko::Color;
use scenery_render::DisplayList;
use scenery_render_vello_cpu::{Area, Renderer};
use softbuffer::PixelFormat;

use crate::timing::StartupTiming;
use crate::{Error, Frame, Handles, Paint};

/// The window's pixel buffer.
type Surface =
    softbuffer::Surface<Arc<dyn Handles>, Arc<dyn Handles>>;

/// Draws frames on the CPU into a window's pixel buffer.
pub(crate) struct CpuPresenter {
    /// The window's buffer, while there's a window to draw to.
    surface: Option<Surface>,
    /// The size `surface` was last given, in physical pixels; zero until
    /// the first frame.
    size: (u32, u32),
    drawing: Drawing,
    /// See `Presenter::draw_time`.
    pub(crate) draw_time: Duration,
}

impl CpuPresenter {
    /// A presenter with no window yet.
    pub(crate) fn new() -> Self {
        Self {
            surface: None,
            size: (0, 0),
            drawing: Drawing::default(),
            draw_time: Duration::ZERO,
        }
    }

    /// Makes `window`'s pixel buffer.
    pub(crate) fn open(
        &mut self,
        window: Arc<dyn Handles>,
        startup: &mut Option<StartupTiming>,
    ) -> Result<(), Error> {
        let context = softbuffer::Context::new(window.clone())?;
        self.surface = Some(Surface::new(&context, window)?);
        self.size = (0, 0);
        if let Some(startup) = startup {
            startup.mark("surface");
            startup.device("vello_cpu, no GPU".to_owned());
        }
        Ok(())
    }

    /// Lets go of the window's buffer; the renderer is kept.
    pub(crate) fn suspend(&mut self) {
        self.surface = None;
    }

    /// Draws `frame`, painted into `list` by `paint`, and presents it.
    /// Returns whether a frame reached the window: not without a buffer.
    pub(crate) fn present(
        &mut self,
        frame: &Frame<'_>,
        list: &mut DisplayList,
        paint: &mut Paint<'_>,
    ) -> Result<bool, Error> {
        let Some(surface) = &mut self.surface else {
            return Ok(false);
        };
        let (Some(width), Some(height)) = (
            NonZeroU32::new(frame.width),
            NonZeroU32::new(frame.height),
        ) else {
            return Ok(false);
        };
        let pixels = |size: u32| {
            u16::try_from(size).map_err(|_| {
                Error::FrameTooLarge(frame.width, frame.height)
            })
        };
        let size = (pixels(frame.width)?, pixels(frame.height)?);
        let mut damage = frame.damage;
        if self.size != (frame.width, frame.height) {
            surface.resize(width, height)?;
            self.size = (frame.width, frame.height);
            damage = None;
        }

        let mut buffer = surface.next_buffer()?;
        let started = Instant::now();
        let age = buffer.age();
        let stride = buffer.byte_stride().get() / 4;
        // Rows are 4-aligned whole pixels, so as `u32`s.
        let pixels: &mut [u32] =
            bytemuck::cast_slice_mut(buffer.data_u8());
        let changed = self.drawing.draw(
            pixels,
            Layout {
                size,
                stride,
                format: PixelFormat::default(),
            },
            age,
            damage,
            list,
            paint,
        );
        self.draw_time = started.elapsed();
        // Only what changed needs copying to the window, whatever was
        // drawn into the buffer.
        match changed {
            Some(changed) => buffer.present_with_damage(changed)?,
            None => buffer.present()?,
        }
        Ok(true)
    }
}

/// How a window's buffer holds its pixels.
#[derive(Clone, Copy, Debug)]
struct Layout {
    /// The frame's size in pixels.
    size: (u16, u16),
    /// How many pixels apart its rows start, at least its width: some
    /// platforms align rows.
    stride: u32,
    /// The order of a pixel's bytes.
    format: PixelFormat,
}

/// How many frames' changes are kept besides the one being drawn, so
/// buffers up to one more than this old are brought up to date rather
/// than drawn whole. macOS's are 3 old, and up to about 5 while the
/// compositor holds on to them; elsewhere they are 1 or 2.
const KEPT_CHANGES: usize = 4;

/// Draws frames into buffers that may hold an earlier one.
#[derive(Default)]
struct Drawing {
    /// The background last drawn, which is under everything.
    background: Option<Color>,
    /// Whether the last frame changed it, as one that is animated does
    /// each frame.
    background_moves: bool,
    /// Made on the first frame, and kept for its buffers and glyph caches.
    renderer: Option<Renderer>,
    /// What each of the last frames changed, in the window, the latest
    /// first: what a buffer older than one frame misses besides this
    /// frame's changes. All of it, if `None`.
    earlier: [Option<Vec<softbuffer::Rect>>; KEPT_CHANGES],
    /// One area as `vello_cpu` draws it, before it is reordered into the
    /// window's buffer; kept for its memory.
    scratch: Vec<u32>,
}

impl Drawing {
    /// Draws a frame into `buffer`, laid out as `layout` says and last
    /// shown `age` frames ago, asking `paint` for no more of it than that
    /// needs. Returns what changed since the last frame, given its
    /// `damage`: `None` if anything may have.
    fn draw(
        &mut self,
        buffer: &mut [u32],
        layout: Layout,
        age: u8,
        damage: Option<&[Rect]>,
        list: &mut DisplayList,
        paint: &mut Paint<'_>,
    ) -> Option<&[softbuffer::Rect]> {
        let size = layout.size;
        let (width, height) = (u32::from(size.0), u32::from(size.1));
        let mut changed: Option<Vec<_>> = damage
            // The background is known only once the frame is painted, so
            // while it changes, all of it is rather than twice.
            .filter(|_| !self.background_moves)
            .map(|damage| {
                damage
                    .iter()
                    .filter_map(|&r| covering(r, width, height))
                    .collect()
            });
        let mut areas = redraw(
            changed.as_deref(),
            age,
            &self.earlier,
            u64::from(width) * u64::from(height),
        );
        let rects: Option<Vec<_>> = areas
            .as_ref()
            .map(|areas| areas.iter().map(rect).collect());
        list.clear();
        let mut background = paint(rects.as_deref(), list);
        self.background_moves =
            self.background.is_some_and(|last| last != background);
        if self.background != Some(background) {
            changed = None;
            if areas.take().is_some() {
                list.clear();
                background = paint(None, list);
            }
        }
        self.background = Some(background);

        let (w, h) = size;
        let renderer =
            self.renderer.get_or_insert_with(|| Renderer::new(w, h));
        if (renderer.width(), renderer.height()) == size {
            renderer.reset();
        } else {
            renderer.resize(w, h);
        }
        list.replay(renderer);
        let whole = Area {
            x: 0,
            y: 0,
            width: size.0,
            height: size.1,
        };
        match areas {
            Some(areas) => {
                for area in areas {
                    draw_area(
                        renderer,
                        background,
                        area,
                        &mut self.scratch,
                        buffer,
                        layout,
                    );
                }
            }
            None if layout.stride == width => {
                // Drawn straight into the window's buffer, then reordered
                // there: no second frame-sized buffer, and one pass over
                // the pixels.
                let frame = &mut buffer[..(width * height) as usize];
                renderer.render(
                    background,
                    bytemuck::cast_slice_mut(frame),
                );
                for pixel in frame {
                    *pixel = to_window_pixel(*pixel, layout.format);
                }
            }
            // Rows the renderer can't write straight into.
            None => draw_area(
                renderer,
                background,
                whole,
                &mut self.scratch,
                buffer,
                layout,
            ),
        }
        self.earlier.rotate_right(1);
        self.earlier[0] = changed;
        self.earlier[0].as_deref()
    }
}

/// The areas to draw into a buffer last shown `age` frames ago (0: never,
/// or unknown), when this frame `changed` these (`None`: anything) and the
/// ones before it `earlier`, the latest first, in a window of `window`
/// pixels; `None` is the whole frame.
///
/// A buffer shown one frame ago misses only this frame's changes; one
/// shown two frames ago, the last frame's too, and so on. Older than
/// `earlier` goes back, or unknown, it is drawn whole. So is a frame
/// whose areas add up to the whole window, as drawing it whole costs no
/// more and needs no copying.
fn redraw(
    changed: Option<&[softbuffer::Rect]>,
    age: u8,
    earlier: &[Option<Vec<softbuffer::Rect>>],
    window: u64,
) -> Option<Vec<Area>> {
    let missed = earlier.get(..usize::from(age).checked_sub(1)?)?;
    let mut areas: Vec<Area> = Vec::new();
    let frames = std::iter::once(changed)
        .chain(missed.iter().map(Option::as_deref));
    for changed in frames {
        for new in changed?.iter().map(area) {
            // What moves changes the same place each frame: once is
            // enough.
            if !areas.iter().any(|a| covers(a, &new)) {
                areas.retain(|a| !covers(&new, a));
                areas.push(new);
            }
        }
    }
    let pixels: u64 = areas
        .iter()
        .map(|a| u64::from(a.width) * u64::from(a.height))
        .sum();
    (pixels < window).then_some(areas)
}

/// Whether all of `inner` is in `outer`.
fn covers(outer: &Area, inner: &Area) -> bool {
    let within = |from: u16, size: u16, start: u16, length: u16| {
        from <= start
            && u32::from(start) + u32::from(length)
                <= u32::from(from) + u32::from(size)
    };
    within(outer.x, outer.width, inner.x, inner.width)
        && within(outer.y, outer.height, inner.y, inner.height)
}

/// `area` in the frame's coordinates.
fn rect(area: &Area) -> Rect {
    let Area {
        x,
        y,
        width,
        height,
    } = *area;
    let [x, y, width, height] = [x, y, width, height].map(f64::from);
    Rect::new(x, y, x + width, y + height)
}

/// `rect` as an area of the frame.
///
/// # Panics
///
/// If it doesn't fit in `u16`s, which the frame was checked to.
fn area(rect: &softbuffer::Rect) -> Area {
    let pixels = |v: u32| {
        u16::try_from(v).expect("the frame was checked to fit in u16")
    };
    Area {
        x: pixels(rect.x),
        y: pixels(rect.y),
        width: pixels(rect.width.get()),
        height: pixels(rect.height.get()),
    }
}

/// Draws `area` of the frame into `scratch`, then reorders it into the
/// window's `buffer`, laid out as `layout` says.
fn draw_area(
    renderer: &mut Renderer,
    background: Color,
    area: Area,
    scratch: &mut Vec<u32>,
    buffer: &mut [u32],
    layout: Layout,
) {
    let width = usize::from(area.width);
    scratch.clear();
    scratch.resize(width * usize::from(area.height), 0);
    renderer.render_area(
        background,
        area,
        bytemuck::cast_slice_mut(scratch),
    );
    let stride = layout.stride as usize;
    for (row, from) in scratch.chunks_exact(width).enumerate() {
        let start = (usize::from(area.y) + row) * stride
            + usize::from(area.x);
        for (to, &from) in
            buffer[start..start + width].iter_mut().zip(from)
        {
            *to = to_window_pixel(from, layout.format);
        }
    }
}

/// The pixels `rect` touches, in a window `width` × `height`; `None` if
/// it touches none.
fn covering(
    rect: Rect,
    width: u32,
    height: u32,
) -> Option<softbuffer::Rect> {
    let window =
        Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    let rect = rect.expand().intersect(window);
    Some(softbuffer::Rect {
        x: rect.x0 as u32,
        y: rect.y0 as u32,
        width: NonZeroU32::new(rect.width() as u32)?,
        height: NonZeroU32::new(rect.height() as u32)?,
    })
}

/// A pixel as `vello_cpu` writes it, premultiplied RGBA8 in memory order,
/// as softbuffer wants it in `format`, opaque: the background is, so a
/// translucent one shows as if over black.
fn to_window_pixel(rgba: u32, format: PixelFormat) -> u32 {
    let [r, g, b, _] = rgba.to_le_bytes();
    let bytes = match format {
        PixelFormat::Rgba8 => [r, g, b, 0xff],
        // BGRA8, everywhere but the web and Android.
        _ => [b, g, r, 0xff],
    };
    u32::from_ne_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use kurbo::Affine;
    use scenery_render::{Paint, RoundedBox, Sink as _};

    use super::*;

    #[test]
    fn damage_covers_every_pixel_it_touches_in_the_window() {
        let covered = |rect| {
            covering(rect, 100, 50)
                .map(|r| (r.x, r.y, r.width.get(), r.height.get()))
        };
        assert_eq!(
            covered(Rect::new(1.5, 2.0, 3.5, 4.0)),
            Some((1, 2, 3, 2))
        );
        assert_eq!(
            covered(Rect::new(-5.0, 40.0, 500.0, 60.0)),
            Some((0, 40, 100, 10))
        );
        assert_eq!(covered(Rect::new(120.0, 0.0, 130.0, 9.0)), None);
    }

    fn pixels(
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> softbuffer::Rect {
        softbuffer::Rect {
            x,
            y,
            width: NonZeroU32::new(width).expect("not empty"),
            height: NonZeroU32::new(height).expect("not empty"),
        }
    }

    #[test]
    fn a_buffer_redraws_what_changed_since_it_was_shown() {
        let now = [pixels(0, 0, 4, 4)];
        // What each frame before it changed, the latest first.
        let earlier: [_; KEPT_CHANGES] = std::array::from_fn(|i| {
            Some(vec![pixels(10 * (i as u32 + 1), 10, 2, 2)])
        });
        let redraw = |changed, age, earlier: &[_]| {
            redraw(changed, age, earlier, 100 * 100)
        };
        // It misses this frame's changes, and those of each frame since
        // it was shown.
        for age in 1..=5 {
            let missed = earlier.iter().flatten().flatten();
            let expected: Vec<_> = now
                .iter()
                .chain(missed.take(usize::from(age) - 1))
                .map(area)
                .collect();
            assert_eq!(
                redraw(Some(&now), age, &earlier),
                Some(expected)
            );
        }
        // Unknown, older, or anything changed: all of it.
        assert_eq!(redraw(Some(&now), 0, &earlier), None);
        assert_eq!(redraw(Some(&now), 6, &earlier), None);
        assert_eq!(redraw(None, 1, &earlier), None);
        // Anything changed in a frame it missed, not in one before.
        let mut unknown = earlier.clone();
        unknown[1] = None;
        assert!(redraw(Some(&now), 2, &unknown).is_some());
        assert_eq!(redraw(Some(&now), 3, &unknown), None);
        // Nothing changed: nothing to draw.
        assert_eq!(redraw(Some(&[]), 1, &earlier), Some(vec![]));
    }

    #[test]
    fn what_several_frames_changed_is_drawn_once() {
        let (whole, part) = (pixels(0, 0, 10, 8), pixels(2, 2, 4, 4));
        for (now, last) in
            [(whole, part), (part, whole), (whole, whole)]
        {
            let earlier = [Some(vec![last]), Some(vec![whole])];
            assert_eq!(
                redraw(Some(&[now]), 3, &earlier, 100),
                Some(vec![area(&whole)])
            );
        }
    }

    #[test]
    fn areas_covering_the_window_draw_it_whole() {
        let halves = [pixels(0, 0, 10, 5), pixels(0, 5, 10, 5)];
        assert_eq!(redraw(Some(&halves), 1, &[], 100), None);
        assert_eq!(
            redraw(Some(&halves[..1]), 1, &[], 100),
            Some(vec![area(&halves[0])])
        );
    }

    /// A window of 20 × 10 pixels, whose buffers are shown in turn.
    struct Window {
        drawing: Drawing,
        buffers: Vec<Vec<u32>>,
        frame: usize,
        /// What each frame was asked to paint.
        asked: Vec<Option<Vec<Rect>>>,
    }

    impl Window {
        fn new(buffers: usize) -> Self {
            Self {
                drawing: Drawing::default(),
                buffers: vec![vec![0; 200]; buffers],
                frame: 0,
                asked: Vec::new(),
            }
        }

        /// Shows a white dot at `x` on `background`. Returns the pixels
        /// of the top row that are white.
        fn show(
            &mut self,
            x: f64,
            background: Color,
            damage: Option<&[Rect]>,
        ) -> Vec<usize> {
            let count = self.buffers.len();
            let age = if self.frame < count { 0 } else { count };
            let buffer = &mut self.buffers[self.frame % count];
            self.frame += 1;
            let asked = &mut self.asked;
            self.drawing.draw(
                buffer,
                Layout {
                    size: (20, 10),
                    stride: 20,
                    format: PixelFormat::Bgra8,
                },
                u8::try_from(age).expect("a few buffers"),
                damage,
                &mut DisplayList::new(),
                &mut |areas, list| {
                    asked.push(areas.map(<[Rect]>::to_vec));
                    list.rect(
                        Affine::IDENTITY,
                        RoundedBox::sharp(dot(x)),
                        Paint {
                            fill: Some(Color::WHITE.into()),
                            stroke: None,
                        },
                    );
                    background
                },
            );
            let white = |&x: &usize| buffer[x] == 0xffff_ffff;
            (0..20).filter(white).collect()
        }
    }

    fn dot(x: f64) -> Rect {
        Rect::new(x, 0.0, x + 1.0, 1.0)
    }

    #[test]
    fn only_what_the_buffer_misses_is_painted() {
        for buffers in 1..=5 {
            let mut window = Window::new(buffers);
            for _ in 0..buffers {
                window.show(0.0, Color::BLACK, None);
            }
            for x in 1..10 {
                let moved = [dot(f64::from(x - 1)), dot(x.into())];
                let shown =
                    window.show(x.into(), Color::BLACK, Some(&moved));
                assert_eq!(shown, [x as usize]);
            }
            // The dot's places since the buffer was shown, each once.
            let mut asked =
                window.asked.pop().flatten().expect("areas");
            asked.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            let first = 9 - buffers as u32;
            let places: Vec<_> =
                (first..10).map(|x| dot(x.into())).collect();
            assert_eq!(asked, places);
        }
    }

    #[test]
    fn a_changed_background_paints_everything() {
        let mut window = Window::new(1);
        window.show(0.0, Color::BLACK, None);
        window.asked.clear();
        // Known only once painted, so painted again; the next frame
        // expects it to change again, and paints everything at once.
        let red = Color::from_rgb8(255, 0, 0);
        for (background, corner) in [
            (red, 0xffff_0000),
            (Color::BLACK, 0xff00_0000),
            (Color::BLACK, 0xff00_0000),
            (Color::BLACK, 0xff00_0000),
        ] {
            window.show(0.0, background, Some(&[]));
            assert_eq!(window.buffers[0][199], corner);
        }
        let nothing = Some(vec![]);
        assert_eq!(
            window.asked,
            [nothing.clone(), None, None, None, nothing]
        );
    }

    #[test]
    fn window_pixels_are_opaque_in_the_platforms_order() {
        let rgba = u32::from_le_bytes([0x12, 0x34, 0x56, 0x80]);
        let bytes =
            |format| to_window_pixel(rgba, format).to_ne_bytes();
        assert_eq!(
            bytes(PixelFormat::Bgra8),
            [0x56, 0x34, 0x12, 0xff]
        );
        assert_eq!(
            bytes(PixelFormat::Rgba8),
            [0x12, 0x34, 0x56, 0xff]
        );
    }

    #[test]
    fn rows_wider_than_the_frame_keep_their_padding() {
        let mut drawing = Drawing::default();
        // 3 × 2 pixels in rows of 4, the last of each untouched.
        let mut buffer = vec![7; 8];
        drawing.draw(
            &mut buffer,
            Layout {
                size: (3, 2),
                stride: 4,
                format: PixelFormat::Bgra8,
            },
            0,
            None,
            &mut DisplayList::new(),
            &mut |_, _| Color::from_rgb8(0, 0, 255),
        );
        let blue = u32::from_ne_bytes([0xff, 0, 0, 0xff]);
        assert_eq!(
            buffer,
            [blue, blue, blue, 7, blue, blue, blue, 7]
        );
    }
}
