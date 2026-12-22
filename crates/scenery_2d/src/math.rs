//! Display equations, their source identities and prepared transitions.

use crate::{Text, Transform};
use kurbo::{Affine, BezPath, Point, Rect, Shape, Size, Vec2};
use peniko::Color;
use scenery_math::{Geometry, MathStyle, PreparedMath, layout};
use scenery_render::{
    Glyph, GlyphMethod, GlyphRun, GlyphStyle, Paint, RoundedBox, Sink,
};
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

/// The sampled transform and opacity of one side of a display edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    /// Transform about the centre of the affected ink, in canvas units.
    pub transform: Transform,
    /// Multiplier for the equation and selection opacities.
    pub opacity: f64,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            transform: Transform::IDENTITY,
            opacity: 1.,
        }
    }
}

/// Independently animated properties of a single equation edit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Presentation {
    /// Terms disappearing from the old layout.
    pub outgoing: Appearance,
    /// Terms appearing in the new layout.
    pub incoming: Appearance,
    /// Progress of retained terms between layouts.
    pub reflow: f64,
    /// Progress of the departing terms towards the incoming terms.
    pub travel: f64,
}

/// A sampled equation. Clones share layout and matching data.
#[derive(Clone, Debug)]
pub struct Equation {
    plan: Arc<Plan>,
    progress: f64,
    slot: Option<usize>,
}
impl PartialEq for Equation {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.plan, &other.plan)
            && self.progress == other.progress
            && self.slot == other.slot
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
    outgoing: Option<Point>,
    incoming: Option<Point>,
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
                outgoing: None,
                incoming: None,
            }),
            progress: 1.,
            slot: None,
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
        self.prepare(input, &[], false)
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
        self.prepare(next.into(), &changes, false)
    }

    /// Change the expression instantly, retaining only matched source identities.
    ///
    /// # Errors
    /// Returns a diagnostic for invalid input or an interrupted edit.
    pub fn set_latex(&self, input: Latex) -> Result<Self, String> {
        self.prepare(input, &[], true)
    }

    /// Use the given presentation in the owning text during this edit.
    #[must_use]
    pub fn with_presentation(mut self, index: usize) -> Self {
        self.slot = Some(index);
        self
    }

    fn prepare(
        &self,
        input: Latex,
        changes: &[(Range<usize>, Range<usize>)],
        instant: bool,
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
        if instant {
            return Ok(Self {
                plan: Arc::new(Plan {
                    initial: self.plan.initial.clone(),
                    from: to.clone(),
                    to,
                    origins,
                    pairs: Vec::new(),
                    leaving: Vec::new(),
                    outgoing: None,
                    incoming: None,
                }),
                progress: 1.,
                slot: None,
            });
        }
        let outgoing = from
            .primitives
            .iter()
            .zip(&used)
            .filter_map(|(p, &used)| (!used).then_some(p.bounds))
            .reduce(|a, b| a.union(b))
            .map(|r| r.center());
        let incoming = to
            .primitives
            .iter()
            .zip(&pairs)
            .filter_map(|(p, id)| id.is_none().then_some(p.bounds))
            .reduce(|a, b| a.union(b))
            .map(|r| r.center());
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
                outgoing,
                incoming,
            }),
            progress: 1.,
            slot: None,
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
                // A return restores the expression as a whole. Entrance
                // properties settle at full opacity, so their own returns
                // cannot reconstruct a reversed entrance.
                slot: None,
            }
        } else {
            Self {
                plan: end.plan.clone(),
                progress: f64::from(progress),
                slot: end.slot,
            }
        }
    }

    fn presentation(&self, edits: &[Presentation]) -> Presentation {
        if self.progress < 1.
            && let Some(slot) = self.slot
            && let Some(edit) = edits.get(slot)
        {
            return *edit;
        }
        let mut state = Presentation {
            reflow: self.progress,
            travel: self.progress,
            ..Presentation::default()
        };
        state.incoming.opacity = self.progress;
        state.outgoing.opacity = 1. - self.progress;
        state
    }

    pub(crate) fn size(&self, text: &Text) -> Size {
        let a = self.plan.from.size;
        let b = self.plan.to.size;
        (a + (b - a) * self.presentation(&text.math_edits).reflow)
            * (text.layout.size / EM)
    }

    fn visible(
        &self,
        size: f64,
        edits: &[Presentation],
    ) -> impl Iterator<Item = Visible<'_>> {
        let plan = &self.plan;
        let state = self.presentation(edits);
        let scale = size / EM;
        let incoming =
            appearance(state.incoming, plan.incoming, scale);
        let mut outgoing =
            appearance(state.outgoing, plan.outgoing, scale);
        if let (Some(a), Some(b)) = (plan.outgoing, plan.incoming) {
            outgoing =
                Affine::translate((b - a) * (state.travel * scale))
                    * outgoing;
        }
        let t = state.reflow;
        let entering = plan.to.primitives.iter().enumerate().map(
            move |(i, p)| {
                let mut item = Visible {
                    primitive: p,
                    bounds: p.bounds,
                    origin: plan.origins[i],
                    opacity: 1.,
                    transform: Affine::IDENTITY,
                };
                if let Some(&Some(old)) = plan.pairs.get(i) {
                    let a = plan.from.primitives[old].bounds;
                    item.bounds = Rect::from_points(
                        a.origin().lerp(p.bounds.origin(), t),
                        Point::new(a.x1, a.y1).lerp(
                            Point::new(p.bounds.x1, p.bounds.y1),
                            t,
                        ),
                    );
                } else {
                    item.opacity = state.incoming.opacity;
                    item.transform = incoming;
                }
                item
            },
        );
        entering
            .chain(plan.leaving.iter().map(move |&(i, id)| {
                let p = &plan.from.primitives[i];
                Visible {
                    primitive: p,
                    bounds: p.bounds,
                    origin: id,
                    opacity: state.outgoing.opacity,
                    transform: outgoing,
                }
            }))
            .filter(|p| {
                p.opacity > 0. && p.transform.determinant() != 0.
            })
    }

    pub(crate) fn centre(
        &self,
        ids: &[usize],
        size: f64,
        edits: &[Presentation],
    ) -> Option<Point> {
        let scale = Affine::scale(size / EM);
        self.visible(size, edits)
            .filter_map(|p| {
                ids.binary_search(&p.origin?).ok()?;
                Some(
                    (p.transform * scale)
                        .transform_rect_bbox(p.bounds),
                )
            })
            .reduce(|a, b| a.union(b))
            .map(|r| r.center())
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
        for Visible {
            primitive: p,
            bounds,
            origin: id,
            opacity: alpha,
            transform: movement,
        } in self.visible(text.layout.size, &text.math_edits)
        {
            let mut transform = frame;
            let mut color = p.color.unwrap_or(text.fill);
            let mut opacity = opacity.clamp(0., 1.) * alpha.min(1.);
            let mut latest = 0;
            if let Some(id) = id {
                for (_, s, centre) in text.math_selections() {
                    if s.primitives.binary_search(&id).is_err() {
                        continue;
                    }
                    s.apply_paint(
                        &mut latest,
                        &mut color,
                        &mut opacity,
                    );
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
                * movement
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
                        method: GlyphMethod::Vector,
                    },
                    std::iter::once(Glyph::new(*id, 0., 0., color)),
                ),
                Draw::Rule => sink.rect(
                    transform,
                    RoundedBox::sharp(bounds.size().to_rect()),
                    paint,
                ),
                Draw::Path(path) => sink.path(transform, path, paint),
            }
        }
    }
}

struct Visible<'a> {
    primitive: &'a Primitive,
    bounds: Rect,
    origin: Option<usize>,
    opacity: f64,
    transform: Affine,
}

fn appearance(
    part: Appearance,
    centre: Option<Point>,
    scale: f64,
) -> Affine {
    if part.transform == Transform::IDENTITY {
        return Affine::IDENTITY;
    }
    let offset = centre.unwrap_or_default().to_vec2() * scale;
    Affine::translate(offset)
        * part.transform.affine()
        * Affine::translate(-offset)
}
