//! Display equations, their source identities and prepared transitions.

use crate::{Text, Transform};
use kurbo::{Affine, BezPath, Point, Rect, Shape, Size, Vec2};
use peniko::Color;
use scenery_math::{Geometry, MathStyle, PreparedMath, layout};
use scenery_render::{Glyph, GlyphRun, GlyphStyle, Paint, Sink};
use std::{ops::Range, sync::Arc};

/// One LaTeX expression, optionally partitioned into units of motion.
#[derive(Clone, Debug)]
pub struct Latex {
    source: Arc<str>,
    groups: Vec<Range<usize>>,
}

impl From<&str> for Latex {
    fn from(source: &str) -> Self {
        Self::from(source.to_owned())
    }
}
impl From<String> for Latex {
    fn from(source: String) -> Self {
        Self {
            source: source.into(),
            groups: Vec::new(),
        }
    }
}
impl<const N: usize> From<[&str; N]> for Latex {
    fn from(parts: [&str; N]) -> Self {
        let mut source = String::new();
        let mut groups = Vec::with_capacity(N);
        for part in parts {
            if !groups.is_empty() {
                source.push(' ');
            }
            let start = source.len();
            source.push_str(part);
            groups.push(start..source.len());
        }
        Self {
            source: source.into(),
            groups,
        }
    }
}

// Layout at a fixed em so font size can itself be animated.
const EM: f64 = 64.;

/// A sampled equation. Clones share layout and matching data.
#[derive(Clone, Debug)]
pub struct Equation {
    plan: Arc<Plan>,
    progress: f64,
}
impl PartialEq for Equation {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.plan, &other.plan)
            && self.progress == other.progress
    }
}

#[derive(Debug)]
struct Plan {
    initial: Arc<Endpoint>,
    from: Arc<Endpoint>,
    to: Arc<Endpoint>,
    // Destination primitive -> previous primitive and original selection identity.
    pairs: Vec<Option<usize>>,
    origins: Vec<Option<usize>>,
    leaving: Vec<(usize, Option<usize>)>,
}

#[derive(Debug)]
struct Endpoint {
    layout: PreparedMath,
    groups: Vec<Range<usize>>,
    primitives: Vec<Primitive>,
    size: Size,
}

#[derive(Debug)]
struct Primitive {
    draw: Draw,
    color: Option<Color>,
    bounds: Rect,
    origin: Vec2,
}
#[derive(Debug, PartialEq)]
enum Draw {
    Glyph(u32, f32),
    Rule,
    Path(Arc<BezPath>),
}

impl Endpoint {
    fn new(input: Latex) -> Result<Arc<Self>, String> {
        let layout = layout(
            input.source.clone(),
            EM as f32,
            MathStyle::Display,
        )
        .map_err(|e| {
            format!("LaTeX {:?} at {:?}: {e}", input.source, e.source)
        })?;
        let size = Size::new(
            layout.width.into(),
            (layout.ascent + layout.descent).into(),
        );
        let offset = Vec2::new(
            -size.width / 2.,
            f64::from(layout.ascent) - size.height / 2.,
        );
        let mut primitives = Vec::new();
        for item in &layout.items {
            let mut push = |draw, bounds: Rect, origin: Point| {
                primitives.push(Primitive {
                    draw,
                    origin: origin - bounds.origin(),
                    color: item.color,
                    bounds: bounds + offset,
                })
            };
            match &item.geometry {
                Geometry::Run { size, glyphs } => {
                    for g in glyphs {
                        push(
                            Draw::Glyph(g.id, *size),
                            g.bounds,
                            Point::new(g.x.into(), g.y.into()),
                        );
                    }
                }
                Geometry::Rect(r) => push(Draw::Rule, *r, r.origin()),
                Geometry::Path(p) => push(
                    Draw::Path(p.clone()),
                    p.bounding_box(),
                    Point::ORIGIN,
                ),
            }
        }
        Ok(Arc::new(Self {
            layout,
            groups: input.groups,
            primitives,
            size,
        }))
    }

    fn units(&self) -> Vec<(Range<usize>, Range<usize>)> {
        if !self.groups.is_empty() {
            return self
                .groups
                .iter()
                .filter_map(|r| {
                    let ids = self.layout.select(r.clone());
                    Some((r.clone(), *ids.first()?..ids.last()? + 1))
                })
                .collect();
        }
        let mut units: Vec<_> = self
            .layout
            .parts
            .iter()
            .filter(|p| !p.primitives.is_empty())
            .map(|p| (p.source.clone(), p.primitives.clone()))
            .collect();
        units.sort_by_key(|(r, _)| std::cmp::Reverse(r.len()));
        units
    }
}

impl Equation {
    /// Typeset a centred display expression.
    ///
    /// # Errors
    /// Returns the source and diagnostic for invalid or unsupported LaTeX.
    pub fn new(input: Latex) -> Result<Self, String> {
        let to = Endpoint::new(input)?;
        let origins: Vec<_> =
            (0..to.primitives.len()).map(Some).collect();
        Ok(Self {
            plan: Arc::new(Plan {
                initial: to.clone(),
                from: to.clone(),
                to,
                pairs: origins.clone(),
                origins,
                leaving: vec![],
            }),
            progress: 1.,
        })
    }

    /// Destination source of this edit.
    pub fn source(&self) -> &Arc<str> {
        &self.plan.to.layout.source
    }

    /// Source range of an explicitly grouped part of the initial equation.
    pub fn part(&self, index: usize) -> Option<Range<usize>> {
        self.plan.initial.groups.get(index).cloned()
    }

    pub(crate) fn select(&self, range: Range<usize>) -> Vec<usize> {
        self.plan.initial.layout.select(range)
    }

    /// Complete visible occurrences, excluding fragments of control sequences.
    pub fn occurrences(
        &self,
        needle: &str,
    ) -> impl Iterator<Item = Range<usize>> {
        self.source().match_indices(needle).filter_map(
            move |(i, s)| {
                let range = i..i + s.len();
                let parts = &self.plan.to.layout.parts;
                let start = i + s.len() - s.trim_start().len();
                let end = i + s.trim_end().len();
                (start < end
                    && parts.iter().any(|p| {
                        p.source.start == start
                            && p.source.end <= end
                            && !p.primitives.is_empty()
                    })
                    && parts.iter().any(|p| {
                        p.source.end == end
                            && p.source.start >= start
                            && !p.primitives.is_empty()
                    }))
                .then_some(range)
            },
        )
    }

    /// Prepare the next destination and pair identical terms once, largest first.
    ///
    /// # Errors
    /// Returns a diagnostic for invalid LaTeX or an interrupted edit.
    pub fn transition(&self, input: Latex) -> Result<Self, String> {
        self.prepare(input, &[])
    }

    /// Replace one or all visible matches in the same source snapshot.
    ///
    /// # Errors
    /// Returns a diagnostic for a missing match or invalid destination.
    pub fn replace(
        &self,
        needle: &str,
        value: &str,
        all: bool,
    ) -> Result<Self, String> {
        let mut next = String::new();
        let mut changes = Vec::new();
        let mut end = 0;
        for range in self.occurrences(needle) {
            next.push_str(&self.source()[end..range.start]);
            let start = next.len();
            next.push_str(value);
            end = range.end;
            changes.push((range, start..next.len()));
            if !all {
                break;
            }
        }
        if changes.is_empty() {
            return Err(format!(
                "missing term {needle:?} in {:?}",
                self.source()
            ));
        }
        next.push_str(&self.source()[end..]);
        self.prepare(next.into(), &changes)
    }

    fn prepare(
        &self,
        input: Latex,
        changes: &[(Range<usize>, Range<usize>)],
    ) -> Result<Self, String> {
        if self.progress != 1. {
            return Err("an equation edit requires a settled starting expression".into());
        }
        let from = self.plan.to.clone();
        let to = Endpoint::new(input)?;
        let mut used = vec![false; from.primitives.len()];
        let mut pairs = vec![None; to.primitives.len()];
        // Exclude edited occurrences before pairing duplicates. Replacing the
        // first n in n+n must leave the second n attached to its own selection.
        let untouched = |a: &Range<usize>, b: &Range<usize>| {
            a.end <= b.start || b.end <= a.start
        };
        let mut old = from.units();
        old.retain(|(r, _)| {
            changes.iter().all(|(a, _)| untouched(r, a))
        });

        for (source, new) in to.units() {
            if changes.iter().any(|(_, b)| !untouched(&source, b)) {
                continue;
            }
            if pairs[new.clone()].iter().any(Option::is_some) {
                continue;
            }
            let Some((_, prev)) = old.iter().find(|(r, prev)| {
                prev.len() == new.len()
                    && from.layout.source[r.clone()]
                        == to.layout.source[source.clone()]
                    && prev.clone().zip(new.clone()).all(|(a, b)| {
                        !used[a]
                            && from.primitives[a].draw
                                == to.primitives[b].draw
                    })
            }) else {
                continue;
            };
            for (a, b) in prev.clone().zip(new) {
                used[a] = true;
                pairs[b] = Some(a);
            }
        }
        // A changed numerator still has a rule. Match remaining rules in paint order.
        let mut rules =
            from.primitives.iter().enumerate().filter_map(
                |(i, p)| {
                    (!used[i] && p.draw == Draw::Rule).then_some(i)
                },
            );
        for (i, p) in to.primitives.iter().enumerate() {
            if p.draw == Draw::Rule && pairs[i].is_none() {
                pairs[i] = rules.next();
            }
        }
        for &i in pairs.iter().flatten() {
            used[i] = true;
        }
        let origins = pairs
            .iter()
            .map(|i| i.and_then(|i| self.plan.origins[i]))
            .collect();
        let leaving = used
            .iter()
            .enumerate()
            .filter_map(|(i, &u)| {
                (!u).then_some((i, self.plan.origins[i]))
            })
            .collect();
        Ok(Self {
            plan: Arc::new(Plan {
                initial: self.plan.initial.clone(),
                from,
                to,
                pairs,
                origins,
                leaving,
            }),
            progress: 1.,
        })
    }

    /// Sample a prepared edit, including the return leg of a round trip.
    pub fn interpolate(&self, end: &Self, progress: f32) -> Self {
        if progress <= 0. {
            return self.clone();
        }
        if progress >= 1. {
            return end.clone();
        }
        // The return action targets the original snapshot. Its own plan
        // describes an earlier edit, so traverse the outgoing plan backwards.
        if Arc::ptr_eq(&self.plan.from, &end.plan.to) {
            Self {
                plan: self.plan.clone(),
                progress: 1. - f64::from(progress),
            }
        } else {
            Self {
                plan: end.plan.clone(),
                progress: f64::from(progress),
            }
        }
    }

    pub(crate) fn size(&self, size: f64) -> Size {
        let a = self.plan.from.size;
        let b = self.plan.to.size;
        (a + (b - a) * self.progress) * (size / EM)
    }
}

impl Equation {
    fn visible(
        &self,
    ) -> impl Iterator<Item = (&Primitive, Rect, Option<usize>, f64)>
    {
        let plan = &self.plan;
        let t = self.progress;
        let entering = plan.to.primitives.iter().enumerate().map(
            move |(i, p)| {
                let (bounds, alpha) = if let Some(old) = plan.pairs[i]
                {
                    let a = plan.from.primitives[old].bounds;
                    (
                        Rect::from_points(
                            a.origin().lerp(p.bounds.origin(), t),
                            Point::new(a.x1, a.y1).lerp(
                                Point::new(p.bounds.x1, p.bounds.y1),
                                t,
                            ),
                        ),
                        1.,
                    )
                } else {
                    (p.bounds, t)
                };
                (p, bounds, plan.origins[i], alpha)
            },
        );
        entering
            .chain(plan.leaving.iter().map(move |&(i, id)| {
                let p = &plan.from.primitives[i];
                (p, p.bounds, id, 1. - t)
            }))
            .filter(|(_, _, _, a)| *a > 0.)
    }

    pub(crate) fn centre(
        &self,
        ids: &[usize],
        size: f64,
    ) -> Option<Point> {
        self.visible()
            .filter_map(|(_, bounds, id, _)| {
                ids.binary_search(&id?).ok().map(|_| bounds)
            })
            .reduce(|a, b| a.union(b))
            .map(|r| Affine::scale(size / EM) * r.center())
    }

    pub(crate) fn paint(
        &self,
        sink: &mut impl Sink,
        text: &Text,
        frame: Affine,
        opacity: f64,
    ) {
        let scale = text.layout.size / EM;
        if scale <= 0. {
            return;
        }
        for (p, bounds, id, alpha) in self.visible() {
            let mut transform = frame;
            let mut color = p.color.unwrap_or(text.fill);
            let mut opacity = opacity.clamp(0., 1.) * alpha.min(1.);
            let mut latest = None;
            if let Some(id) = id {
                for (i, s, centre) in text.math_selections() {
                    if s.primitives.binary_search(&id).is_err() {
                        continue;
                    }
                    if latest.is_none_or(|j| i > j) {
                        color = s.fill;
                        latest = Some(i);
                    }
                    opacity *= s.opacity.clamp(0., 1.);
                    if s.transform != Transform::IDENTITY {
                        transform *= s.movement(centre).0;
                    }
                }
            }
            if opacity <= 0. {
                continue;
            }
            let color = color
                .with_alpha(color.components[3] * opacity as f32);
            let transform = transform
                * Affine::scale(scale)
                * Affine::translate(
                    bounds.origin().to_vec2() + p.origin,
                );
            let paint = Paint {
                fill: Some(color.into()),
                stroke: None,
            };
            match &p.draw {
                Draw::Glyph(id, size) => sink.glyphs(
                    GlyphRun {
                        transform,
                        font: &self.plan.to.layout.font,
                        font_size: *size,
                        normalized_coords: &[],
                        style: GlyphStyle::Fill,
                    },
                    std::iter::once(Glyph::new(*id, 0., 0., color)),
                ),
                Draw::Rule => sink.rect(
                    transform,
                    bounds.size().to_rect().to_rounded_rect(0.),
                    paint,
                ),
                Draw::Path(path) => sink.path(transform, path, paint),
            }
        }
    }
}
