//! Scrolling: moving what is in a node together, by the shift of the
//! space it is placed in.

use kurbo::{Rect, Vec2};

use super::Ui;
use crate::flags::Flags;
use crate::node::NodeId;

impl Ui {
    /// Scrolls what is in `id` by `to` logical pixels from where layout
    /// put it, from the next frame on, while its style clips it. Returns
    /// whether `id` is live.
    ///
    /// What is in it is placed in a space of its own from the first time,
    /// so scrolling costs the same however much that is.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "scrolling is built on it next")
    )]
    pub(crate) fn scroll_to(&mut self, id: NodeId, to: Vec2) -> bool {
        if !self.contains(id) {
            return false;
        }
        let place = &mut self.places[id.slot()];
        if !place.scrolls {
            place.scrolls = true;
            self.spaces.add_within(id);
            // What is in it is placed again, in the new space.
            self.mark(id, Flags::TRANSFORM);
        }
        let space = self.spaces.within(id);
        self.spaces.scroll(space, to);
        self.mark(id, Flags::SCROLL);
        true
    }

    /// The space the children of `id` are placed in.
    pub(super) fn space_in(&self, id: NodeId) -> u32 {
        let place = &self.places[id.slot()];
        if place.scrolls {
            self.spaces.within(id)
        } else {
            place.space
        }
    }

    /// From a place in the space of what is in `id`, which has one, to
    /// the same in the space `id` is in.
    pub(super) fn shift_within(&self, id: NodeId) -> Vec2 {
        self.spaces
            .outer(self.spaces.within(id))
            .map_or(Vec2::ZERO, |(_, _, shift)| shift)
    }

    /// Damages `area` of `space`, where it shows in its window.
    pub(super) fn damage_in(&mut self, space: u32, area: Rect) {
        let (mut at, mut area) = (space, area);
        while let Some((node, outer, shift)) = self.spaces.outer(at) {
            area = area + shift;
            let place = &self.places[node.slot()];
            if place.reach.clips {
                area = area.intersect(place.rect);
            }
            at = outer;
        }
        self.windows[self.spaces.window(at)].damage.add(area);
    }

    /// Settles the space of what is in `id`, just placed or scrolled, and
    /// damages where that shows if it moved. `clips_again` says that `id`
    /// started or stopped clipping it.
    pub(super) fn scroll_settled(
        &mut self,
        id: NodeId,
        clips_again: bool,
    ) {
        let place = &self.places[id.slot()];
        let (outer, clips) = (place.space, place.reach.clips);
        let area = place.rect;
        let window = self.spaces.window(outer);
        let scale = self.windows[window].scale;
        let space = self.spaces.within(id);
        let before = self.spaces.window(space);
        let moved = self.spaces.settle(space, outer, clips, scale);
        if clips_again || (moved && !clips) {
            // Unclipped, it shows, or showed, anywhere.
            for window in [before, window] {
                let window = &mut self.windows[window];
                window.damage.add(window.size.to_rect());
            }
        } else if moved {
            self.damage_in(outer, area);
        }
        if moved && self.access_changes.wanted {
            // They are described by their places in the window.
            let below: Vec<_> =
                self.descendants(id).skip(1).collect();
            self.access_changes.marked.extend(below);
        }
    }
}

#[cfg(test)]
mod tests {
    use kurbo::{Point, Size};
    use peniko::Color;
    use scenery_render_vello_cpu::{Area, Renderer};

    use super::*;
    use crate::harness::Harness;
    use crate::style::{
        Display, Overflow, Position, Shadow, Styled, px,
    };
    use crate::{Div, WindowId, div, text};

    const SIZE: (u16, u16) = (120, 90);

    fn random(seed: u64) -> impl FnMut(usize) -> usize {
        let mut state = seed;
        move |n| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        }
    }

    /// A box that may draw anything the UI does, of a few pixels.
    fn random_div(next: &mut impl FnMut(usize) -> usize) -> Div {
        let color = Color::from_rgb8(
            next(256) as u8,
            next(256) as u8,
            next(256) as u8,
        );
        let size = |n: usize| px(n as f64 / 2.0);
        let mut node =
            div().width(size(next(120))).min_height(size(20));
        if next(3) > 0 {
            node = node.background(color);
        }
        let node = match next(12) {
            0 | 1 => node.overflow(Overflow::Hidden).height(size(80)),
            2 => node.box_shadow([Shadow::new(px(3.0), px(4.0))
                .blur(px(5.0))
                .color(color)]),
            3 => node.outline_width(px(2.5)).outline_color(color),
            4 => node.opacity(0.5),
            5 => {
                node.position(Position::Relative).left(size(next(30)))
            }
            6 => {
                node.position(Position::Absolute).top(size(next(90)))
            }
            7 => node.border_width(px(1.5)).border_color(color),
            8 => node.border_radius(px(7.0)).overflow(Overflow::Clip),
            9 => node.display(Display::Flex),
            _ => node,
        };
        match next(4) {
            0 => node.child(text("Rafting")),
            _ => node,
        }
    }

    /// The whole window drawn from nothing, with nothing left out.
    fn drawn(
        ui: &Ui,
        window: WindowId,
        renderer: &mut Renderer,
    ) -> Vec<[u8; 4]> {
        renderer.reset();
        let all = Rect::ZERO.inflate(1e6, 1e6);
        ui.paint_within(window, all, &[all], renderer, |_, _| {});
        let pixels = usize::from(SIZE.0) * usize::from(SIZE.1);
        let mut rgba = vec![[0; 4]; pixels];
        renderer.render(Color::WHITE, rgba.as_flattened_mut());
        rgba
    }

    /// Draws the last frame's damage alone into `kept`, which holds the
    /// frame before.
    fn redraw(
        ui: &Ui,
        window: WindowId,
        renderer: &mut Renderer,
        kept: &mut [[u8; 4]],
    ) {
        let (_, scale) = ui.viewport(window);
        let (w, h) = (f64::from(SIZE.0), f64::from(SIZE.1));
        let all = Rect::new(0.0, 0.0, w, h);
        let areas: Vec<_> = ui
            .damage(window)
            .rects()
            .iter()
            .map(|r| r.scale_from_origin(scale).expand())
            .map(|r| r.intersect(all))
            .collect();
        renderer.reset();
        ui.paint_areas(window, &areas, renderer, |_, _| {});
        for area in areas {
            let (x, y) = (area.x0 as u16, area.y0 as u16);
            let (width, height) =
                (area.width() as u16, area.height() as u16);
            let area = Area {
                x,
                y,
                width,
                height,
            };
            let row = usize::from(width);
            let mut rgba = vec![[0; 4]; row * usize::from(height)];
            renderer.render_area(
                Color::WHITE,
                area,
                rgba.as_flattened_mut(),
            );
            for (at, from) in rgba.chunks_exact(row).enumerate() {
                let start = (usize::from(y) + at)
                    * usize::from(SIZE.0)
                    + usize::from(x);
                kept[start..start + row].copy_from_slice(from);
            }
        }
    }

    /// Whether two colours look the same: a blurred shadow fades out a
    /// little past its bounds, by one or so of 255.
    fn same(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 2)
    }

    /// Changes something, at random, in `root`'s tree.
    fn change(
        ui: &mut Ui,
        root: NodeId,
        next: &mut impl FnMut(usize) -> usize,
    ) {
        let nodes: Vec<_> = ui.descendants(root).collect();
        let a = nodes[next(nodes.len())];
        let b = nodes[next(nodes.len())];
        match next(10) {
            0..=2 => drop(ui.mount(a, random_div(next))),
            3 => drop(ui.append(a, b)),
            4 if nodes.len() > 30 => drop(ui.remove(a)),
            5 => {
                let wide = next(70) as f64;
                ui.set_style(a, |s| s.width(px(wide)));
            }
            6 => {
                let overflow = match next(2) {
                    0 => Overflow::Hidden,
                    _ => Overflow::Visible,
                };
                ui.set_style(a, |s| s.overflow(overflow));
            }
            _ => {
                let mut by = || next(120) as f64 / 3.0 - 10.0;
                let to = Vec2::new(by(), by());
                ui.scroll_to(a, to);
            }
        }
    }

    /// Painting and drawing only what each frame damages leaves the
    /// window as doing all of it does, whatever scrolls, moves or goes.
    #[test]
    fn redrawing_the_damage_is_redrawing_everything() {
        for scale in [1.0, 1.5] {
            let mut next = random(0x9E37_79B9_7F4A_7C15);
            let mut ui = Ui::new();
            let window = ui.add_window();
            let (w, h) = (f64::from(SIZE.0), f64::from(SIZE.1));
            ui.set_viewport(window, Size::new(w, h) / scale, scale);
            let root = ui.content(window);
            let mut renderer = Renderer::new(SIZE.0, SIZE.1);
            let mut kept = drawn(&ui, window, &mut renderer);
            for frame in 0..1_500 {
                for _ in 0..=next(2) {
                    change(&mut ui, root, &mut next);
                }
                ui.frame();
                let now = drawn(&ui, window, &mut renderer);
                redraw(&ui, window, &mut renderer, &mut kept);
                if let Some(at) = (0..now.len())
                    .find(|&at| !same(kept[at], now[at]))
                {
                    let stride = usize::from(SIZE.0);
                    let (x, y) = (at % stride, at / stride);
                    panic!(
                        "frame {frame} at {scale}: {x}, {y} is {:?}, \
                         not {:?}; damage {:?}",
                        kept[at],
                        now[at],
                        ui.damage(window)
                    );
                }
            }
        }
    }

    /// A list of ten 20 px rows in a 50 px box at (10, 30).
    fn list(h: &mut Harness) -> (NodeId, Vec<NodeId>) {
        let row = |_| div().height(px(20.0)).background(Color::BLACK);
        let list = h.mount(
            div()
                .position(Position::Absolute)
                .left(px(10.0))
                .top(px(30.0))
                .width(px(40.0))
                .height(px(50.0))
                .overflow(Overflow::Hidden)
                .children((0..10).map(row)),
        );
        h.frame();
        let rows = h.ui().children(list).collect();
        (list, rows)
    }

    #[test]
    fn scrolling_moves_what_is_inside_as_one() {
        let mut h = Harness::new();
        let (list, rows) = list(&mut h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 25.0));
        h.frame();
        let at = Rect::new(10.0, 5.0, 50.0, 25.0);
        assert_eq!(h.rect(rows[0]), at, "scrolled out of view");
        assert_eq!(h.rect(rows[2]), at + Vec2::new(0.0, 40.0));
        let window = h.window();
        let hit = |h: &Harness, y| {
            h.ui().hit_test(window, Point::new(20.0, y))
        };
        assert_eq!(hit(&h, 31.0), Some(rows[1]));
        assert_eq!(hit(&h, 79.0), Some(rows[3]));
        assert_eq!(hit(&h, 20.0), Some(h.root()), "clipped");

        // From then on nothing in it is placed again.
        let placed = |h: &Harness| {
            let ui = h.ui();
            rows.iter()
                .map(|r| ui.places[r.slot()].composed)
                .collect::<Vec<_>>()
        };
        let before = placed(&h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 5.0));
        h.frame();
        assert_eq!(placed(&h), before);
        let shown = Rect::new(10.0, 30.0, 50.0, 80.0);
        assert_eq!(h.ui().damage(window).rects(), [shown]);
        assert_eq!(hit(&h, 31.0), Some(rows[0]));
    }

    #[test]
    fn a_scrolled_list_in_a_scrolled_list_adds_up() {
        let mut h = Harness::new();
        let (outer, _) = list(&mut h);
        let inner = h
            .ui_mut()
            .mount(
                outer,
                div()
                    .height(px(30.0))
                    .overflow(Overflow::Hidden)
                    .child(div().height(px(90.0))),
            )
            .unwrap();
        h.frame();
        let row = h.ui().children(inner).next().unwrap();
        let before = h.rect(row);
        h.ui_mut().scroll_to(inner, Vec2::new(0.0, 7.0));
        h.ui_mut().scroll_to(outer, Vec2::new(3.0, 180.0));
        h.frame();
        assert_eq!(h.rect(row), before - Vec2::new(3.0, 187.0));

        // Its space goes with it, and another takes its place.
        h.ui_mut().remove(inner).unwrap();
        h.frame();
        let (other, rows) = list(&mut h);
        h.ui_mut().scroll_to(other, Vec2::new(0.0, 1.0));
        h.frame();
        assert_eq!(h.rect(rows[0]).y0, 29.0);
    }

    #[test]
    fn a_screen_reader_is_told_where_scrolled_nodes_are() {
        let mut h = Harness::new();
        let (list, _) = list(&mut h);
        let label = h.ui_mut().mount(list, text("Last")).unwrap();
        let window = h.window();
        h.ui_mut().set_accessible(window, true);
        h.frame();
        h.ui_mut().take_access_update(window).unwrap();
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 200.0));
        h.frame();
        let update = h.ui_mut().take_access_update(window).unwrap();
        let name = accesskit::NodeId(label.to_bits());
        let (_, node) =
            update.nodes.iter().find(|(id, _)| *id == name).unwrap();
        assert_eq!(node.bounds().unwrap().y0, 30.0);
    }

    #[test]
    fn scrolling_is_in_whole_pixels() {
        let mut h = Harness::new();
        let (list, rows) = list(&mut h);
        let window = h.window();
        let size = Size::new(200.0, 100.0);
        h.ui_mut().set_viewport(window, size, 1.5);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 1.0));
        h.frame();
        // 1.5 physical pixels, so two.
        assert_eq!(h.rect(rows[0]).y0, 30.0 - 2.0 / 1.5);
        h.ui_mut().set_viewport(window, size, 1.0);
        h.frame();
        assert_eq!(h.rect(rows[0]).y0, 29.0, "at a new scale too");
    }
}
