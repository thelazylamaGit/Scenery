//! Presenting on the CPU, with no GPU at all: frames are drawn with
//! `vello_cpu` and handed to the window through softbuffer.

use std::num::NonZeroU32;
use std::sync::Arc;

use kurbo::Rect;
use peniko::Color;
use scenery_render_vello_cpu::{Area, Renderer};

use crate::timing::StartupTiming;
use crate::{Error, Frame, Handles};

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
    /// The background last shown, which is under everything.
    background: Option<Color>,
    /// Made on the first frame, and kept for its buffers and glyph caches.
    renderer: Option<Renderer>,
    /// What the last frame changed, in the window: what a buffer two
    /// frames old misses besides this frame's changes.
    last_changed: Vec<softbuffer::Rect>,
    /// One area as `vello_cpu` draws it, before it is reordered into the
    /// window's buffer; kept for its memory.
    scratch: Vec<u32>,
}

impl CpuPresenter {
    /// A presenter with no window yet.
    pub(crate) fn new() -> Self {
        Self {
            surface: None,
            size: (0, 0),
            background: None,
            renderer: None,
            last_changed: Vec::new(),
            scratch: Vec::new(),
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

    /// Draws `frame` and presents it. Returns whether a frame reached the
    /// window: not without a buffer.
    pub(crate) fn present(
        &mut self,
        frame: &Frame<'_>,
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
        let (w, h) = (pixels(frame.width)?, pixels(frame.height)?);
        let mut damage = frame.damage;
        if self.size != (frame.width, frame.height) {
            surface.resize(width, height)?;
            self.size = (frame.width, frame.height);
            damage = None;
        }
        if self.background.replace(frame.background)
            != Some(frame.background)
        {
            damage = None;
        }

        let renderer =
            self.renderer.get_or_insert_with(|| Renderer::new(w, h));
        if (renderer.width(), renderer.height()) == (w, h) {
            renderer.reset();
        } else {
            renderer.resize(w, h);
        }
        frame.list.replay(renderer);

        let changed: Option<Vec<_>> = damage.map(|damage| {
            damage
                .iter()
                .filter_map(|&r| {
                    covering(r, frame.width, frame.height)
                })
                .collect()
        });
        let mut buffer = surface.buffer_mut()?;
        let window = u64::from(frame.width) * u64::from(frame.height);
        let age = buffer.age();
        match redraw(
            changed.as_deref(),
            age,
            &self.last_changed,
            window,
        ) {
            Redraw::Areas(areas) => {
                for area in areas {
                    draw_area(
                        renderer,
                        frame.background,
                        area,
                        &mut self.scratch,
                        &mut buffer,
                        frame.width,
                    );
                }
            }
            Redraw::Whole => {
                // Drawn straight into the window's buffer, then reordered
                // there: no second frame-sized buffer, and one pass over
                // the pixels.
                renderer.render(
                    frame.background,
                    bytemuck::cast_slice_mut(&mut buffer),
                );
                for pixel in buffer.iter_mut() {
                    *pixel = to_window_pixel(*pixel);
                }
            }
        }
        // Only what changed needs copying to the window, whatever was
        // drawn into the buffer.
        match &changed {
            Some(changed) => buffer.present_with_damage(changed)?,
            None => buffer.present()?,
        }
        self.last_changed = changed.unwrap_or_else(|| {
            vec![softbuffer::Rect {
                x: 0,
                y: 0,
                width,
                height,
            }]
        });
        Ok(true)
    }
}

/// What a frame draws into the window's buffer.
#[derive(Debug, PartialEq, Eq)]
enum Redraw {
    /// Only these areas; the rest of the buffer already holds the frame.
    Areas(Vec<Area>),
    /// The whole frame.
    Whole,
}

/// What to draw into a buffer last shown `age` frames ago (0: never, or
/// unknown), when this frame `changed` these areas (`None`: anything)
/// and the last one `last_changed` those, in a window of `window` pixels.
///
/// A buffer shown one frame ago misses only this frame's changes; one
/// shown two frames ago, the last frame's too. Older, as softbuffer
/// doesn't keep more frames, or unknown, it is drawn whole. So is a frame
/// whose areas add up to the whole window, as drawing it whole costs no
/// more and needs no copying.
fn redraw(
    changed: Option<&[softbuffer::Rect]>,
    age: u8,
    last_changed: &[softbuffer::Rect],
    window: u64,
) -> Redraw {
    let Some(changed) = changed else {
        return Redraw::Whole;
    };
    let areas: Vec<_> = match age {
        1 => changed.iter().map(area).collect(),
        2 => changed.iter().chain(last_changed).map(area).collect(),
        _ => return Redraw::Whole,
    };
    let pixels: u64 = areas
        .iter()
        .map(|a| u64::from(a.width) * u64::from(a.height))
        .sum();
    if pixels >= window {
        Redraw::Whole
    } else {
        Redraw::Areas(areas)
    }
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
/// window's `buffer`, a frame `stride` pixels wide.
fn draw_area(
    renderer: &mut Renderer,
    background: Color,
    area: Area,
    scratch: &mut Vec<u32>,
    buffer: &mut [u32],
    stride: u32,
) {
    let width = usize::from(area.width);
    scratch.clear();
    scratch.resize(width * usize::from(area.height), 0);
    renderer.render_area(
        background,
        area,
        bytemuck::cast_slice_mut(scratch),
    );
    let stride = stride as usize;
    for (row, from) in scratch.chunks_exact(width).enumerate() {
        let start = (usize::from(area.y) + row) * stride
            + usize::from(area.x);
        for (to, &from) in
            buffer[start..start + width].iter_mut().zip(from)
        {
            *to = to_window_pixel(from);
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
/// as softbuffer wants it: `0x00RRGGBB`. The background is opaque, so the
/// alpha is dropped; a translucent one shows as if over black.
fn to_window_pixel(rgba: u32) -> u32 {
    let [r, g, b, _] = rgba.to_le_bytes();
    u32::from_le_bytes([b, g, r, 0])
}

#[cfg(test)]
mod tests {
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

    fn rect(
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
        let now = [rect(0, 0, 4, 4)];
        let last = [rect(10, 10, 2, 2)];
        let window = 100 * 100;
        // Shown last frame: it misses only this frame's changes.
        assert_eq!(
            redraw(Some(&now), 1, &last, window),
            Redraw::Areas(vec![area(&now[0])])
        );
        // Shown two frames ago: the last frame's too.
        assert_eq!(
            redraw(Some(&now), 2, &last, window),
            Redraw::Areas(vec![area(&now[0]), area(&last[0])])
        );
        // Unknown, older, or anything changed: all of it.
        assert_eq!(
            redraw(Some(&now), 0, &last, window),
            Redraw::Whole
        );
        assert_eq!(
            redraw(Some(&now), 3, &last, window),
            Redraw::Whole
        );
        assert_eq!(redraw(None, 1, &last, window), Redraw::Whole);
        // Nothing changed: nothing to draw.
        assert_eq!(
            redraw(Some(&[]), 1, &last, window),
            Redraw::Areas(vec![])
        );
    }

    #[test]
    fn areas_covering_the_window_draw_it_whole() {
        let halves = [rect(0, 0, 10, 5), rect(0, 5, 10, 5)];
        assert_eq!(redraw(Some(&halves), 1, &[], 100), Redraw::Whole);
        assert_eq!(
            redraw(Some(&halves[..1]), 1, &[], 100),
            Redraw::Areas(vec![area(&halves[0])])
        );
    }

    #[test]
    fn window_pixels_are_0rgb() {
        let rgba = u32::from_le_bytes([0x12, 0x34, 0x56, 0xff]);
        assert_eq!(to_window_pixel(rgba), 0x0012_3456);
    }
}
