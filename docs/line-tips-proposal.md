# Proposal: any shape as a line's tip

**Status (2026-12-30): an idea to come back to, not agreed or started.** Not
a priority. Code marked *proposed* is intended syntax, not an existing API.

## The idea

Let a line or path end in any ordinary shape, and remove the separate `Tip`
type. Following a path comes first, as it is useful even if tips stay as they
are.

```rust
// Now
Line::new(a, b).end_tip(Tip::circle(6.0))
// Proposed
Line::new(a, b).end_tip(Circle::new(6.0))
```

## Why

- **There are two of each shape:** `Circle` and `Tip::circle`, `Triangle` and
  `Tip::triangle`, `Chevron` and `Tip::chevron`.
- **Only three shapes can be tips,** and a tip's size can't be animated.
- **Charts already use real shapes.** `LineSeries` turns each `Tip` into a
  `Circle`, `Triangle` or `Chevron` and places it with code of its own.
- **In scripts the name misleads:** `rounded_triangle(..)` reads as a shape to
  add to the scene, but only makes a tip. With this change it would go away.
  Without it, rename it to `Tip::rounded_triangle`, as in Rust.

## Steps

1. **Follow a path.** Give the position and direction at any point along a
   line or path, for any object to follow. Also what moving an object along a
   curve needs.
2. **Take any shape as a tip.** The line places the shape with step 1. This is
   how SVG's markers work: any drawing, placed and turned by the line.
3. **Remove `Tip`,** and move charts and scripts over.

Stopping after step 1 is fine.

## What the line must still do

A tip isn't only a shape turned to the line's direction. The line also:

- stops its stroke at the tip's back edge, so its cap and dashes don't show
  through;
- shrinks both tips together when they don't fit on a short line;
- keeps each tip at the end of the visible part, as `reveal` and the offsets
  change;
- draws tips in its own colour and opacity.

So this removes the copied shapes, under 200 lines, but not the fitting.

Tips were separate objects before, and were made fields of the line because of
the special cases that caused. Read [why](scenery-2d.md#tips-today) before
starting: the difference here is that the line, not the tip's own transform,
stays in charge of where the tip goes.

## To settle first

1. **Colour.** Does a tip with no colour set take the line's? This went wrong
   before: with "none" meaning "the line's colour", animating from it had to
   look the colour up on the line.
2. **Position.** What happens when someone sets or animates a tip's position
   or rotation: an error, ignored, or an offset from where the line puts it?
3. **How far a shape reaches back,** which the line needs to know where to
   stop. A triangle, chevron and circle know theirs; what of a group or text?
4. **Cost.** Most lines have no tips, and must not get larger or slower. Compare
   the painting cost of lines with tips before and after.
