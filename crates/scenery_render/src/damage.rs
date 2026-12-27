//! What has to be drawn again.

use kurbo::Rect;

/// The parts of a picture that changed since it was last drawn: all that has
/// to be drawn again. Kept as a few rectangles, merged as they overlap, so
/// two small changes far apart don't redraw everything between them.
///
/// ```
/// use kurbo::Rect;
/// use scenery_render::Damage;
///
/// let mut damage = Damage::default();
/// damage.add(Rect::new(0.0, 0.0, 10.0, 10.0));
/// damage.add(Rect::new(5.0, 5.0, 20.0, 20.0));
/// damage.add(Rect::new(90.0, 0.0, 95.0, 5.0));
/// assert_eq!(
///     damage.rects(),
///     [Rect::new(0.0, 0.0, 20.0, 20.0), Rect::new(90.0, 0.0, 95.0, 5.0)],
/// );
/// ```
#[derive(Clone, Debug, Default)]
pub struct Damage {
    rects: Vec<Rect>,
}

impl Damage {
    /// Beyond this many rectangles they merge into their bounds: a
    /// presenter gains little from more.
    const MOST: usize = 8;

    /// The changed areas, none overlapping another.
    #[must_use]
    #[inline]
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    /// Whether nothing changed.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// The smallest rectangle around every changed area.
    #[must_use]
    #[inline]
    pub fn bounds(&self) -> Option<Rect> {
        self.rects.iter().copied().reduce(|a, b| a.union(b))
    }

    /// Adds `rect`, merging it with any it overlaps. One that covers no
    /// area, or isn't finite, adds nothing.
    #[inline]
    pub fn add(&mut self, rect: Rect) {
        if rect.is_zero_area() || !rect.is_finite() {
            return;
        }
        let mut rect = rect;
        // Merging can make a rectangle overlap others it didn't; repeat
        // until it overlaps none.
        while let Some(at) = self
            .rects
            .iter()
            .position(|r| !r.intersect(rect).is_zero_area())
        {
            rect = rect.union(self.rects.swap_remove(at));
        }
        self.rects.push(rect);
        if self.rects.len() > Self::MOST {
            let bounds = self.bounds().expect("not empty");
            self.rects.clear();
            self.rects.push(bounds);
        }
    }

    /// Keeps only what is inside `area`.
    #[inline]
    pub fn clip(&mut self, area: Rect) {
        self.rects.retain_mut(|rect| {
            *rect = rect.intersect(area);
            !rect.is_zero_area()
        });
    }

    /// Forgets every change, once they have been drawn.
    #[inline]
    pub fn clear(&mut self) {
        self.rects.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_merges_what_overlaps_and_keeps_what_doesnt() {
        let mut damage = Damage::default();
        damage.add(Rect::new(0.0, 0.0, 10.0, 10.0));
        damage.add(Rect::new(100.0, 0.0, 110.0, 10.0));
        assert_eq!(damage.rects().len(), 2);
        // Joins the first, and the union then reaches the second.
        damage.add(Rect::new(5.0, 0.0, 101.0, 5.0));
        assert_eq!(
            damage.rects(),
            [Rect::new(0.0, 0.0, 110.0, 10.0)]
        );
        damage.add(Rect::ZERO);
        assert_eq!(damage.rects().len(), 1);
    }

    #[test]
    fn many_far_apart_changes_become_their_bounds() {
        let mut damage = Damage::default();
        for i in 0..=Damage::MOST {
            let x = i as f64 * 20.0;
            damage.add(Rect::new(x, 0.0, x + 1.0, 1.0));
        }
        let last = Damage::MOST as f64 * 20.0 + 1.0;
        assert_eq!(damage.rects(), [Rect::new(0.0, 0.0, last, 1.0)]);
    }
}
