# How a path's drawn part is measured

Status: implemented 2026-12-06 (`scenery_2d::Trim`, `Path::trim_by`).

A path draws from `start` to `end`, each 0 to 1. What "half way" means
depends on the path, so a path chooses how it is measured:

```rust
Path::new(points).end(&progress).trim_by(Trim::Length)
axes.plot(|x| x.sin()).end(&progress) // Axes paths use Trim::X
```

## What other libraries do

| Measure | Used by | Suits |
|---|---|---|
| Equal share per segment | MotionGfx's `Trace`, Manim's `Create` | Paths of equal segments; the cheapest |
| Distance along the curve | Motion Canvas (`Line`, `Spline`), SVG and CSS `stroke-dashoffset`, D3's draw-on transition | Drawing shapes on at a steady pen speed |
| Horizontal position | ECharts, Highcharts, D3 chart reveals (usually a growing clip rectangle) | Plots and time series |

Manim's graphs reveal in step with x only because its `plot` samples
evenly in x: its segment shares happen to be equal. A fitted plot (ours
fits curves within a tolerance, so its segments are uneven) or unevenly
sampled data does not have that luck: its drawn end runs ahead in some
places and lags in others.

## Decisions

- **One enum and one setter, `trim_by(Trim)`, not a flag or a method per
  measure.** There are three measures, and could be a fourth (`Y`, for
  vertical reveals); `.end_by_length()` and friends would need a method per
  measure for `start` and `end` alike. It is a separate setter rather than
  an argument to `end` because it applies to `start` and `end` together,
  so `.end(&progress)` reads the same everywhere. It is declared like
  `line_cap`: a property, so it can be fixed, follow a signal, or change
  mid-scene, at no extra cost.
- **`#[non_exhaustive]`**, so adding `Y` later breaks nobody.
- **`Segments` stays the default for plain paths.** It matches MotionGfx's
  `Trace` frame for frame, which `trace.rs` was written to do, and nothing
  existing changes. `Length` is arguably what Motion Canvas or SVG users
  expect; making it the default changes every drawn-on path, and would
  disagree with core's `Trace` unless core changes too. That is its own
  proposal.
- **`Axes` plots and data lines default to `X`.** A graph's reveal means
  "draw up to this x" nearly always, and `trim_by` overrides it. Its axis
  lines and grid keep `Segments`: they aren't data.
- **`X` is defined for every path, so the setter needs no validation.** It
  measures from the start's x to the end's x, so a path drawn leftwards
  works. A path that doubles back is drawn up to where it first reaches the
  target x. A path ending at its start's x has no horizontal progress, and
  falls back to `Length`, which draws it steadily rather than not at all.
- **`plot_over(x, f)`** joined `plot(f)`, for a curve covering part of the
  axes, as Manim's `plot(f, x_range=…)` does. The sine example needed it:
  its curve starts 1 unit right of the circle.
- **Lengths are measured per trim, not stored.** A trim runs only when
  `start`, `end`, the measure or the geometry changes; the painter keeps
  its result otherwise. Storing per-segment lengths would cost memory on
  every path for a case not yet measured as slow. The one-byte
  measure fits in `Path`'s existing padding, so it adds nothing (a test
  pins the size, now 88 bytes).
- **Accuracy.** `Length` finds points on curves to 1e-3 path units and is
  exact on straight segments; `X` is exact on straight segments and solves
  the curve's x on curved ones.

## Not done

- Clipping (a rectangle that reveals everything under it): what chart
  libraries use when areas and several series reveal together. A single
  line doesn't need it.
- `Trim::Y`, until something reveals vertically.
