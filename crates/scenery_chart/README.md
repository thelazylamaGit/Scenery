# scenery_chart

Chart maths with no scene, timeline or renderer: what D3's d3-array,
d3-scale and d3-format do, as plain functions and small `Copy` values, so an
animated chart, an editor panel or an SVG export can share it.

- `Linear`, `Pow` (and `Pow::sqrt`) and `Log` scales map a domain onto a
  range and back, widen it to round values (`nice`) and pick round ticks.
- `ticks`, `tick_increment`, `tick_step` and `nice` are D3's algorithms on
  their own, including fractional tick counts and exact decimal steps.
- `NumberFormat` writes labels: fixed decimals, percentages or SI prefixes,
  with a currency symbol, thousands grouping and trimmed zeros. A scale's
  `tick_format` fills in the precision its ticks need, as D3's does.

The tests check against values D3 produced; each names the D3 call. Two
differences are deliberate: formats without a precision write whole numbers
(D3 writes six decimals), and ties round up as JavaScript's `toFixed` does,
which Rust's formatting doesn't (it rounds them to even).

Curve and area builders, series helpers, time scales and zoom paths follow;
see [charts.md](../../docs/charts.md).
