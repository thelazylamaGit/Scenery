# scenery_chart

Chart maths with no scene, timeline or renderer: what D3's d3-array,
d3-scale, d3-format and d3-shape do, as plain functions and small `Copy` values, so an
animated chart, an editor panel or an SVG export can share it.

`upper_envelope` bounds the linear interpolation of several series
over their combined coverage, for fitting a shared view without merging their
rendered paths or requiring matching sample times.

- `Linear`, `Pow` (and `Pow::sqrt`) and `Log` scales map a domain onto a
  range and back, widen it to round values (`nice`) and pick round ticks.
  `Scale` lets an axis use any of them for mapping, inversion, ticks and labels,
  with each scale choosing its default format and tick precision.
- `ticks`, `tick_increment`, `tick_step` and `nice` are D3's algorithms on
  their own, including fractional tick counts and exact decimal steps.
- `Lines` draws lines and areas through data into a `BezPath` with a
  `Curve` (linear, monotone, natural spline, steps), breaking at missing
  points, as d3-shape's `line` and `area`. It refills the path and keeps its
  buffers, so an animated chart rebuilds without allocating.
- `Series` borrows samples in order of x and gives what a plot of part of
  them needs: the window over an x range with interpolated ends (an
  iterator straight into `Lines`), values between samples, the extent a y
  axis fits, and M4 decimation for series far longer than the plot is wide.
- `SeriesSampler` shares finite ordered data validated once, interpolates a
  point at any x and exposes a borrowed `Series` for the other queries.
  `prefix_maximum()` prepares a `PrefixMaximum`: running-high queries include
  the interpolated current value, take logarithmic time and work in any seek
  order. Only users of that statistic allocate its table.
- `NumberFormat` writes labels: fixed decimals, percentages or SI prefixes,
  with a currency symbol, thousands grouping and trimmed zeros. A scale's
  `tick_format` fills in the precision its ticks need, as D3's does.

The tests check against values D3 produced; each names the D3 call. The
aim is D3's behaviour, not its output to the last JavaScript quirk: formats
without a precision write whole numbers (D3 writes six decimals), and exact
halves round to even as Rust formats them (JavaScript rounds them up).

With the `time` feature, `Time` maps Unix milliseconds onto positions,
selects UTC calendar ticks (milliseconds through years) and rounds domains
to their interval. `TimeFormat` defaults to D3's multi-scale labels, or
accepts a validated Jiff strftime pattern (`%b %Y`, `%d %b`). `jiff` is
re-exported for parsing timestamps. No timezone database is included.

`ZoomPath` follows D3's van Wijk–Nuij interpolation between x domains or
2D `ZoomView` values (named `center` and `width` fields), including a pan's
pullback and a suggested duration. `fit_ceiling` fits an optional conservative upper
bound over the whole path, with headroom and an averaged look-ahead;
the resulting `Ceiling` shares one table and samples by progress alone.
Its bound covers the series' linear interpolation over progress 0–1;
overshooting curves need additional room.

For positive prices above a zero baseline, `fit_price_ceiling` returns a
small `Copy` `PriceCeiling`: exact endpoint headroom and a fitted inverse-height
trajectory, with an envelope for intervening peaks. This sampled fitting
policy matches the supplied NVDA scene; use `fit_ceiling` when a conservative
interval bound for arbitrary data is needed.

See [charts.md](../../docs/charts.md) for the plan and decisions.
