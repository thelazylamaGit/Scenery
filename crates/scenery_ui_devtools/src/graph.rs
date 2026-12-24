//! The graph of frames: a bar for each, to look into one or a range of,
//! and to zoom.
//!
//! One widget, as there may be over a thousand bars.

use std::rc::Rc;
use std::time::Duration;

use kurbo::{Affine, Rect};
use peniko::Color;
use scenery_render::{DisplayList, Paint, RoundedBox, Sink};
use scenery_ui::devtools::Pass;
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{Key, KeyboardEvent, NamedKey};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{EventCx, PaintCx, Widget};

use crate::frames::{Frame, FramesSection};

/// The least the graph's height stands for, so that frames that hardly do
/// anything look it.
const LEAST: Duration = Duration::from_micros(100);

/// The narrowest and the widest a bar is, with the gap after it.
const NARROWEST: f64 = 2.0;
const WIDEST: f64 = 10.0;

/// How much a wheel's line zooms by.
const LINE: f64 = 1.15;

/// How many pixels of a touchpad count as a wheel's line.
const PIXELS: f64 = 20.0;

const CHOSEN: Color = Color::from_rgb8(0x2f, 0x4a, 0x73);

pub(crate) struct Graph {
    section: FramesSection,
    /// The frame pressed, from which a drag chooses.
    from: Option<u64>,
}

impl Graph {
    pub(crate) fn new(section: FramesSection) -> Self {
        Self {
            section,
            from: None,
        }
    }

    /// What the height stands for when it shows `frames`.
    pub(crate) fn top(frames: &[&Rc<Frame>]) -> Duration {
        let took = frames.iter().map(|f| f.took).max();
        took.unwrap_or_default().max(LEAST)
    }

    /// The frame at `x` of `width`, past either end too.
    fn at(&self, x: f64, width: f64) -> Option<u64> {
        let (first, last) = self.section.viewed()?;
        let bar = bar_width(width, last - first + 1);
        let along = (x / bar).floor().max(0.0) as u64;
        Some((first + along).min(last))
    }

    /// Moves the end of what is chosen `by` frames, or all of it to
    /// there unless `extend`.
    fn step(&mut self, by: i64, extend: bool) {
        let section = self.section;
        let Some((_, last)) = section.viewed() else {
            return;
        };
        let (a, b) = section.chosen().unwrap_or((last + 1, last + 1));
        // The end that was moved last is the one away from `from`.
        let from = self.from.filter(|_| extend).unwrap_or(a);
        let end = if from == b { a } else { b };
        let end = end.saturating_add_signed(by);
        let from = if extend { from } else { end };
        self.from = Some(from);
        section.choose(from, end);
    }
}

/// How wide a bar is when `count` share `width`.
fn bar_width(width: f64, count: u64) -> f64 {
    (width / count.max(1) as f64).min(WIDEST)
}

impl Widget for Graph {
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        let section = self.section;
        let Some(viewed) = section.viewed() else {
            return;
        };
        let size = cx.size();
        let bar = bar_width(size.width, viewed.1 - viewed.0 + 1);
        let mut fill = |rect: Rect, color: Color| {
            let paint = Paint {
                fill: Some(color.into()),
                stroke: None,
            };
            list.rect(
                Affine::IDENTITY,
                RoundedBox::sharp(rect),
                paint,
            );
        };
        if let Some((a, b)) = section.chosen()
            && a <= viewed.1
            && b >= viewed.0
        {
            let from = a.max(viewed.0) - viewed.0;
            let to = b.min(viewed.1) - viewed.0 + 1;
            // One of many must still be seen.
            let x0 = from as f64 * bar;
            let x1 = (to as f64 * bar).max(x0 + NARROWEST);
            fill(Rect::new(x0, 0.0, x1, size.height), CHOSEN);
        }
        section.with_frames(viewed, |frames| {
            let top = Self::top(frames).as_secs_f64();
            // Where there are more than fit, the slowest of those that
            // share a place, as that is what is looked for.
            let shared = (NARROWEST / bar).ceil().max(1.0) as usize;
            let width = bar * shared as f64;
            let gap = if width >= 3.0 { 1.0 } else { 0.0 };
            for (at, frames) in frames.chunks(shared).enumerate() {
                let slowest = frames.iter().max_by_key(|f| f.took);
                let Some(frame) = slowest else { continue };
                let x0 = at as f64 * width;
                let mut y1 = size.height;
                for &(pass, took) in &frame.passes {
                    let part = took.as_secs_f64() / top;
                    let y0 = y1 - part * size.height;
                    let rect =
                        Rect::new(x0, y0, x0 + width - gap, y1);
                    fill(rect, color(pass));
                    y1 = y0;
                }
            }
        });
    }

    fn pointer(
        &mut self,
        cx: &mut EventCx<'_>,
        event: &PointerEvent,
    ) {
        let Some(point) = cx.point() else { return };
        let width = cx.size().width;
        let at = self.at(point.x, width);
        match event {
            PointerEvent::Down(_) => {
                let Some(at) = at else { return };
                cx.capture_pointer();
                let extend = cx.modifiers().shift();
                let from = self.from.filter(|_| extend);
                let from = from.unwrap_or(at);
                self.from = Some(from);
                self.section.choose(from, at);
            }
            PointerEvent::Move(_)
                if cx.flags().contains(scenery_ui::Flags::ACTIVE) =>
            {
                if let (Some(from), Some(at)) = (self.from, at) {
                    self.section.choose(from, at);
                }
            }
            PointerEvent::Scroll(scroll) => {
                let (x, y) = match scroll.delta {
                    ScrollDelta::LineDelta(x, y) => {
                        (f64::from(x), f64::from(y))
                    }
                    ScrollDelta::PixelDelta(by) => {
                        (by.x / PIXELS, by.y / PIXELS)
                    }
                    ScrollDelta::PageDelta(x, y) => {
                        (f64::from(x) * 10.0, f64::from(y) * 10.0)
                    }
                };
                let (x, y) = if cx.modifiers().shift() {
                    (x + y, 0.0)
                } else {
                    (x, y)
                };
                if x.abs() > y.abs() {
                    self.section.pan(-x / 10.0);
                } else if y != 0.0 {
                    let part = (point.x / width).clamp(0.0, 1.0);
                    self.section.zoom(LINE.powf(-y), part);
                }
                // The panel stays where it is.
                cx.prevent_default();
            }
            _ => return,
        }
        cx.request_paint();
    }

    fn key(&mut self, cx: &mut EventCx<'_>, event: &KeyboardEvent) {
        if !event.state.is_down() {
            return;
        }
        let extend = cx.modifiers().shift();
        match &event.key {
            Key::Named(NamedKey::ArrowLeft) => {
                self.step(-1, extend);
            }
            Key::Named(NamedKey::ArrowRight) => self.step(1, extend),
            Key::Named(NamedKey::Escape)
                if self.section.chosen().is_some() =>
            {
                self.from = None;
                self.section.follow();
            }
            Key::Character(c) if matches!(&**c, "+" | "=") => {
                self.section.zoom(0.5, 0.5);
            }
            Key::Character(c) if &**c == "-" => {
                self.section.zoom(2.0, 0.5);
            }
            _ => return,
        }
        cx.prevent_default();
        cx.stop_propagation();
        cx.request_paint();
    }
}

/// The colour a pass has in the graph, and beside its name.
pub(crate) fn color(pass: Pass) -> Color {
    match pass {
        Pass::Update => Color::from_rgb8(0x9a, 0xa1, 0xad),
        Pass::Restyle => Color::from_rgb8(0xc5, 0x8a, 0xf9),
        Pass::Show => Color::from_rgb8(0xf2, 0x8b, 0x82),
        Pass::Layout => Color::from_rgb8(0x8a, 0xb4, 0xf8),
        Pass::Compose => Color::from_rgb8(0x78, 0xd9, 0xec),
        Pass::Record => Color::from_rgb8(0x81, 0xc9, 0x95),
        _ => Color::from_rgb8(0xfd, 0xd6, 0x63),
    }
}
