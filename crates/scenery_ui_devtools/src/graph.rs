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
use scenery_ui::style::{Var, var};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{Key, KeyboardEvent, NamedKey};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{EventCx, PaintCx, Widget};

use crate::frames::{Frame, FramesSection, Part};

/// The least the graph's height stands for, so that frames that hardly do
/// anything look it.
const LEAST: Duration = Duration::from_micros(100);

/// The narrowest a bar is, with the gap after it, and the widest unless
/// zoomed in.
const NARROWEST: f64 = 2.0;
const WIDEST: f64 = 10.0;

/// How much a wheel's line zooms by.
const LINE: f64 = 1.15;

/// How many pixels of a touchpad count as a wheel's line.
const PIXELS: f64 = 20.0;

/// Every part a bar can have.
const PARTS: [Part; 8] = [
    Part::Pass(Pass::Update),
    Part::Pass(Pass::Style),
    Part::Pass(Pass::Animate),
    Part::Pass(Pass::Layout),
    Part::Pass(Pass::Position),
    Part::Pass(Pass::DrawList),
    Part::Pass(Pass::Other),
    Part::Render,
];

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
        let view = self.section.viewed()?;
        let part = (x / width).clamp(0.0, 1.0);
        let at = (view.start + part * view.count).floor() as u64;
        Some(at.min(view.frames().1))
    }

    /// Moves the end of what is chosen `by` frames, or all of it to
    /// there unless `extend`.
    fn step(&mut self, by: i64, extend: bool) {
        let section = self.section;
        let Some((_, last)) = section.kept() else {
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

impl Widget for Graph {
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        let section = self.section;
        let size = cx.size();
        section.fits(size.width / WIDEST);
        let Some(view) = section.viewed() else {
            return;
        };
        let viewed = view.frames();
        let bar = size.width / view.count;
        // One at an edge may be only partly in view.
        let x = |frame: u64| {
            let x = (frame as f64 - view.start) * bar;
            x.clamp(0.0, size.width)
        };
        let mut fill = |rect: Rect, color: Option<Color>| {
            let Some(color) = color else { return };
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
            // One of many must still be seen.
            let x0 = x(a);
            let x1 = x(b + 1).max(x0 + NARROWEST);
            fill(
                Rect::new(x0, 0.0, x1, size.height),
                cx.color_var(var("chosen")),
            );
        }
        // Looked up once, not for each bar.
        let colors =
            PARTS.map(|part| (part, cx.color_var(color(part))));
        let color_of = |kind: Part| {
            colors.iter().find(|(part, _)| *part == kind)?.1
        };
        section.with_frames(viewed, |frames| {
            let top = Self::top(frames).as_secs_f64();
            // Where there are more than fit, the slowest of those that
            // share a place, as that is what is looked for.
            let shared = (NARROWEST / bar).ceil().max(1.0) as u64;
            let gap = if bar >= 3.0 { 1.0 } else { 0.0 };
            // By number, so that they share with the same ones wherever
            // the view is.
            let place = |f: &Rc<Frame>| f.number / shared;
            for frames in frames.chunk_by(|a, b| place(a) == place(b))
            {
                let slowest = frames.iter().max_by_key(|f| f.took);
                let Some(frame) = slowest else { continue };
                let first = place(frame) * shared;
                let (x0, x1) = (x(first), x(first + shared) - gap);
                let mut y1 = size.height;
                for &(kind, took) in &frame.passes {
                    let part = took.as_secs_f64() / top;
                    let y0 = y1 - part * size.height;
                    let rect = Rect::new(x0, y0, x1.max(x0), y1);
                    fill(rect, color_of(kind));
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
                if self.section.is_held() =>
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

/// The variable with the colour a part has in the graph, and beside its
/// name.
pub(crate) fn color(part: Part) -> Var {
    let Part::Pass(pass) = part else {
        return var("part-render");
    };
    match pass {
        Pass::Update => var("part-update"),
        Pass::Style => var("part-style"),
        Pass::Animate => var("part-animate"),
        Pass::Layout => var("part-layout"),
        Pass::Position => var("part-position"),
        Pass::DrawList => var("part-draw-list"),
        _ => var("part-other"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_it_reads_is_set() {
        let sheet = include_str!("panel.css");
        let names = PARTS.map(|part| color(part).name());
        for name in names.into_iter().chain(["chosen"]) {
            assert!(
                sheet.contains(&format!("--{name}: #")),
                "{name}"
            );
        }
    }
}
