# Rust review: scenery_2d Text and the performance follow-up

Reviewed as library code: Text storage/painting introduced in `8e510a6`,
the `211d1a7` optimization diff, and this follow-up's propagation change.
The crate uses edition 2024; no explicit MSRV is declared. Applied the
rust-review and rust-best-practices skills. Tests, strict clippy, formatting
and doctests passed; pedantic clippy was also run. The most important
correctness issue was font edits failing to request a redraw. The findings
below are fixed; no outstanding must-fix finding remains in this scope.

## Must fix

### 1. Font edits do not request a redraw (fixed)

**Location:** `crates/scenery_2d/src/world/view.rs:43` (`fonts_mut`).

**Rule:** rust-review §3, Correctness; `World::is_changed` promises to tell
consumers when another frame is necessary.

**Problem:** `fonts_mut` set `texts_stale`, but `update` cleared it without
setting a consumer-visible change. A host that had called `clear_changes`
could skip the new text layout entirely.

**Fix:** mark the view changed when lending mutable fonts, just as lending
the camera or background already does:

```rust
self.view_changed = true;
self.texts_stale = true;
```

`font_edits_request_a_redraw_after_layout_is_updated` tests that the change
survives update and can be acknowledged with `clear_changes`.

### 2. Later outlines could cover earlier fills (fixed)

**Location:** `crates/scenery_2d/src/paint/text.rs:64` (paint passes).

**Rule:** rust-review §3, Correctness; Text's documented outline-behind-fill
contract applies to the whole text.

**Problem:** emitting outline/fill pairs per layout run could put a later
run's stroke over an earlier run's fill. Selection transforms can make runs
overlap, so this is observable even when their original lines do not overlap.

**Fix:** borrow the same runs in two passes, all outlines followed by fills:

```rust
if let Some(outline) = &outline {
    paint(Layer::Outline, GlyphStyle::Stroke(outline));
}
paint(Layer::Fill, GlyphStyle::Fill);
```

`every_runs_outline_is_behind_every_fill` covers multiple layout runs. The
existing single-run, selection and bit-identical parity tests remain.

## Should fix

### 3. Reshaping discarded reusable span allocations (fixed)

**Location:** `crates/scenery_2d/src/kinds/text.rs:264` (`Text::shape`).

**Rule:** AGENTS.md, “Only allocate what a case needs”; rust-best-practices
§3, ownership and borrowing: reuse owned storage instead of copying it.

**Problem:** clearing `Vec<Vec<PaintSpan>>` dropped every inner allocation;
constructing new vectors then allocated again whenever layout or selections
needed remapping. There was no need to discard buffers for surviving runs.

**Fix:** resize the outer collection, then clear and reuse each surviving
run's inner vector:

```rust
spans.resize_with(layout.runs.len(), Vec::new);
for (run, run_spans) in layout.runs.iter().zip(spans) {
    run_spans.clear();
    // Rebuild this run's spans into its retained allocation.
}
```

The collections are owned caches used for random access, not vectors collected
only to return. This removes allocations by inspection; no reshaping-time
performance claim is made.

### 4. Sparse propagation repeated function setup per dirty subtree (fixed)

**Location:** `crates/scenery_2d/src/world/update.rs:33`,
`crates/scenery_2d/src/world/nodes.rs:115`.

**Rule:** AGENTS.md, measure CPU changes by instruction count; the task's
requirement that adding Text should preserve non-text performance.

**Problem:** text-related compilation changes made propagation setup more
expensive, and the sparse path invoked it separately for every dirty
subtree. Ten thousand small subtrees amplified a five-instruction difference
into 50,000 instructions. Inline hints also affected unchanged tree code.

**Fix:** accept borrowed row iterators and flatten the existing subtree ranges
into one call when several roots are dirty:

```rust
rows.iter().flat_map(|&row| self.tree.subtree_rows(row))
```

Keep a single subtree as a slice, and remove the propagation inline hint.
The iterator preserves order and repeated overlaps; it does not collect or
clone data. Existing randomized tests compare sparse updates with a full
recomputation after writes, removals and reparenting. See
[instruction counts and controlled experiments](scenery-2d.md#follow-up-cause-and-fix-of-the-non-text-regressions).

## Consider

Pedantic clippy reports numeric-conversion warnings in existing geometry,
glyph conversion, tests and benchmarks. The render boundary intentionally
narrows layout coordinates to f32. No new lint suppression, conversion
policy, public API or MSRV change was introduced for those warnings.

## What's already good

- No unsafe code, borrow-checker-only clones, new bool parameters, or returned
  vectors collected merely to provide an iterator were added.
- `Range::clone` copies two indices; the glyph iterator's clone copies cursor
  and closure state. Neither clones text, layout, fonts or glyph buffers.
- Splitting immutable tree borrows from mutable node columns makes the
  propagation iterator safe without interior mutability or allocation.
- Glyph colour/opacity and nested transforms preserve the existing arithmetic;
  text parity remains bit-identical under its established comparison rules.

No windows were visually checked and no audio was heard. Offline/backend
tests do not establish either.
