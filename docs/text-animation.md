# Text animation and native GPU text

**Status: planned.** Scenery already shapes plain text and animates selections.
The new work below is unstarted. Start with the two independent experiments
in phase 1. Either can proceed without the other.

Use this page to track delivery. Check a box when its acceptance criteria
pass, link the test or commit beside it, and update the design here when a
decision changes. Record why in the decision log. Keep public usage in the
crate READMEs once the APIs ship.

## What should work

These sketches describe the desired authoring experience. Names and Rust
signatures are provisional. Each example uses a fresh scene.

### Rearrange an equation

~~~rust
let equation = scene.add(
    Math::latex("a^2 + b^2 = c^2")
        .font_size(96.0)
        .color("b^2", YELLOW),
);

scene.compile([
    equation.fade_in().over(ms(500)),
    wait(ms(400)),
    equation.morph_to("a^2 = c^2 - b^2").over(ms(1200)),
    wait(ms(1000)),
])
~~~

Move the three squared terms and equals sign to their new positions.
Keep the exponent with its base and carry yellow with the matched term.
Fade out the plus and fade in the minus. Allow explicit groups such as
~~~text
["a^2", "+", "b^2", "=", "c^2"]
~~~
when the author wants to choose the units of motion. Typeset the complete
expression together so that grouping preserves mathematical spacing.

### Edit a sum

~~~rust
let equation = scene.add(
    Math::latex(r"1 + 2 + \cdots + n").font_size(52.0),
);

scene.compile([
    wait(ms(400)),
    equation.append(r" = \frac{n(n+1)}{2}").over(ms(900)),
    wait(ms(300)),
    equation.replace_all("n", "100").over(ms(900)),
    wait(ms(500)),
    equation.replace_all("100", "n").over(ms(900)),
    wait(ms(400)),
])
~~~

Replace all three variables together, including the two in the numerator.
The fraction rule and surrounding terms must follow the new layout.
Match math tokens so replacing a variable cannot corrupt a command name.

### Explain code

~~~rust
let code = scene.add(
    Code::rust("fn square(x: i32) -> i32 {\n    x * x\n}")
        .font_size(36.0),
);

scene.compile([
    code.select("square").fill().to(YELLOW).over(ms(300)),
    code.replace_all("i32", "f64").over(ms(700)),
    code.replace("x * x", "x.powi(2)").over(ms(800)),
])
~~~

Keep unchanged tokens visible during edits. A multiline insertion should
move retained lines and preserve highlighting. Plain text should also gain
the shared edits without requiring math or language dependencies.

## Starting point and ownership

- [scenery_text](../crates/scenery_text/README.md) owns Parley, font
  registration, positioned runs, source clusters and layout caching.
  Keep ordinary labels lightweight. Allocate semantic information only for
  content that uses it. See [text caching](text-caching.md).
- Proposed optional scenery_math and scenery_code adapters supply math
  layout and syntax information respectively. Code still uses Parley.
  Preserve the font choices, offsets and advances of typeset math directly.
- [scenery_2d](scenery-2d.md) owns objects, their prepared resources and
  [painting](../crates/scenery_2d/src/paint/text.rs). A prepared expression
  needs ordered glyphs and shapes, a baseline, bounds and associations to
  nested parts. A part can own multiple glyphs or generated geometry.
- [scenery_motiongfx](authoring-architecture.md) owns author-facing
  operations, matching and lowering to MotionGfx. Keep existing
  [selection handles](../crates/scenery_motiongfx/src/canvas/text.rs),
  instant set_content and source snapshot semantics intact. MotionGfx
  remains the only timeline. No fork change is currently expected.
- [scenery_render](../crates/scenery_render/README.md) already carries
  positioned glyph runs, variation coordinates and per-glyph transforms.
  Keep layout, source identities and matching out of the renderer.
  [scenery_render_wgpu](render.md) owns GPU resources and fallback decisions.

## Implementation checklist

### 1. Validate the two main risks

- [ ] **1A. Analytic rendering.** Extract Fira Sans outlines with skrifa.
  Prototype a WGSL quad shader with horizontal and vertical curve bands,
  winding and pixel-footprint antialiasing. Compare with Vello at small
  sizes, during rotation and through a 0.1× to 100× zoom. Include counters,
  sharp corners, thin scripts and a math font with cubic outlines. Record
  failures, approximation error and timings before choosing the production
  representation.
- [ ] **1B. Source mapping.** Typeset the two equations above through Typst
  and through MiTeX plus Typst. Walk nested frames with accumulated
  transforms. Emit positioned runs and rules through the existing sink.
  Demonstrate selecting a squared term, a single repeated variable, a whole
  numerator and a fraction including its rule. Verify bounds and placement
  against unannotated output. Include non-ASCII input and malformed LaTeX.
  Record which parts can be recovered automatically.

The glyph work in phase 2 depends on 1A. Player controls and startup
measurements can start independently. Phase 3 depends on 1B and can use the existing
Vello backend while native glyph rendering is under development.

### 2. Native glyphs and optional Vello

- [ ] Cache outlines in font units by stable font data identity, face index,
  glyph ID and normalized variation coordinates. Share geometry across
  sizes, colours and transforms. Handle composite and empty glyphs, bound
  cubic conversion error and define cache limits and device recreation.
- [ ] Upload persistent metadata, band indices and curves. Emit instances
  with the composed transform, colour, clip and glyph reference. Test
  premultiplied blending, mirrored transforms, culling and selection pivots.
- [ ] Add glyph runs to the [planner](../crates/scenery_render_wgpu/src/plan.rs).
  Generalize the [two-pipeline overlap logic](../crates/scenery_render_wgpu/src/layers.rs).
  Verify overlapping shapes, glyphs and fallback paths retain paint order.
  Reuse compatible clips and masks. Track glyph draws and cache misses.
- [ ] **No Vello draws.** Verify filled glyphs, selections, math rules and
  supported shapes render with zero vector fallback items. Route unsupported
  strokes, colour glyphs, paths and group effects to a capable fallback or
  report the limitation explicitly.
- [ ] **No Vello initialization.** Add a native entry point that needs no
  borrowed Vello renderer. Resolve fallback requirements before drawing.
- [ ] **No Vello dependency.** Depend on wgpu directly. Feature-gate Vello
  and its recorder, retaining compatibility by default. Unsupported frames
  must produce an actionable error.

#### Player startup and controls

Today the [player](../crates/scenery_player/src/lib.rs) initializes Vello
even for Backend::Wgpu and submits the controls as a Vello overlay. Aim
for a shapes-only movie with visible controls to reach first presentation
without creating any Vello pipelines. Add text to that test once native
glyphs land.

- [ ] Record a baseline with SCENERY_STARTUP_TIMING=1 using the existing
  [startup report](../crates/scenery_player/GPU.md). Compare repeated
  release launches of the same movie, window size, adapter and driver.
  Separate cold and warm pipeline caches. Report median time to first
  presentation and the individual setup phases before and after.
- [ ] Paint [playback controls](../crates/scenery_player/src/playback.rs)
  through the existing scenery_render sink after the movie, outside its
  clips. Reuse rectangles, segments and circles. Give the play triangle
  a native drawing path so pausing never triggers a vector fallback.
  Keep clock and input handling shared. Test playing, paused, scrubbing,
  resizing and display scaling with zero fallback draws.
- [ ] Own wgpu device, surface and presentation setup in the player.
  Preserve adapter fallback, resize and resume handling, pipeline caching
  and startup reporting. Isolate Vello-specific demo APIs behind a feature.
  In hybrid builds create Vello only on first use and measure that frame
  separately to catch a stall during playback.
- [ ] Verify the native player build has no Vello in its normal dependency
  tree. Run the controls on a shapes-only movie and a text-and-shapes
  movie. Update the GPU notes with measured results before claiming a
  startup improvement.

### 3. Optional mathematical typesetting

- [ ] Support native Typst math and a documented LaTeX math subset. Pin
  compatible dependencies, bundle a licensed math font and test reproducible
  layout without system fonts. Evaluate New Computer Modern first.
- [ ] Preserve original source ranges through conversion. Try mapped
  conversion or instrumentation if the converter only yields a string.
  Use surrounding elements for generated shapes where reliable. Offer
  explicit parts when a mapping is ambiguous. Report unsupported commands
  against the author's source.
- [ ] Cache unique layouts by content, syntax, layout inputs and font
  revision. Resolve authored endpoints before playback. Check repeated
  sampling, scaling and recolouring invoke no typesetter. Verify a
  fraction and scripts paint on both backends, including native rules.

### 4. Shared matching and edits

- [ ] Prepare immutable endpoint layouts and a plan of matched, entering
  and leaving parts. Prefer explicit identities, then equal subexpressions,
  unchanged sequences and moved content. Use deterministic one-to-one
  pairing for duplicates. Avoid matching both a parent and its children
  independently. Respect shaped clusters, ligatures and bidirectional runs.
- [ ] Implement morph_to, append, replace, replace_all and removal. Allow
  selection by occurrence. Resolve simultaneous edits against one starting
  snapshot and reject overlapping edits. Preserve matched styles unless
  the destination overrides them. Fade unmatched content locally.
- [ ] Lower transition identity and progress to ordinary MotionGfx tracks.
  Paint from the sampled state and immutable resources. Never replay edits
  to reconstruct a frame. Define interruption, reverse and concurrent edit
  semantics before exposing them. Report ambiguous inputs at compile time
  with the caller location, including unresolved signal-driven endpoints.
- [ ] Add headless examples for both equations and a plain-text edit.
  Compare direct seeks, forward playback and backward seeks at identical
  times, including boundaries and midpoints. Check composition with
  transforms, easing, waits and independent selection animations.

### 5. Code explainers

- [ ] Evaluate Tree-sitter for tokens and structural selection. Start with
  Rust, a reproducible monospace font and optional language dependencies.
  Preserve source offsets, whitespace and syntax colours as code changes.
- [ ] Match lines then tokens. Support line ranges, identifiers, animated
  highlighting and multiline edits. Test repeated identifiers, indentation,
  incomplete snippets and seeking through the code example.

### 6. Measure and refine

- [ ] Extend [GPU comparisons](../crates/scenery_render_wgpu/tests/against_vello.rs)
  and [frame benchmarks](../crates/scenery_render_wgpu/benches/frames.rs).
  Cover 100 labels, 10,000 coloured glyphs, 500 independently moving letters,
  nested fractions, scrolling code, 100 rearranged terms and mixed layers.
- [ ] Separate cold preparation, warm cache, sampling, instance generation,
  GPU time, memory, binary size and build time. Use scripts/callgrind/ab.sh
  for CPU instruction counts and GPU timings for shader costs. Record the
  hardware, revisions and visual comparisons with results.
- [ ] Decide whether dense small text warrants [MSDF](https://github.com/Chlumsky/msdfgen).
  If justified, share outline extraction and test atlas quality, eviction,
  zoom transitions and seek consistency. Derive thresholds from measurements.

## References and decisions

- [manimgx typesetting](https://github.com/academa-labs/manimgx/blob/1fb4dd7327bf5ed7d0c40d022c05cb816455ae1d/rust/engine/src/typeset.rs)
  calls MiTeX's convert_math, walks Typst frames and falls back to enclosing
  tagged elements when spans lack a main-source origin. Its
  [matching animation](https://github.com/academa-labs/manimgx/blob/1fb4dd7327bf5ed7d0c40d022c05cb816455ae1d/src/manimgx/animation/matching.py)
  uses TeX strings as keys and permits explicit remapping. The conversion
  returns a string, so phase 1B must still validate original LaTeX offsets.
- [Typst frames](https://docs.rs/typst/latest/typst/layout/enum.FrameItem.html),
  [glyph spans](https://docs.rs/typst/latest/typst/text/struct.Glyph.html)
  and [MiTeX](https://github.com/mitex-rs/mitex) are the starting points
  for layout. Borrow named grouping ideas from the parked velyst_motiongfx
  crate while keeping Bevy out of Scenery.
- [Slug reference shaders](https://github.com/EricLengyel/Slug) inform the
  analytic experiment. Check licensing before adapting code or assets.

### Decision log

| Date | Decision | Reason or revisit condition |
| --- | --- | --- |
| 2026-12-16 | Prototype analytic glyphs first | Zoom quality matters for explainers. Revisit after small-text comparisons and GPU measurements. |
| 2026-12-16 | Prepare complete endpoint layouts | Preserve spacing and arbitrary-time sampling. Validate source mapping before fixing the public API. |
| 2026-12-16 | Defer write-in, outline morphing and full TeX documents | Initial examples need movement, reflow and localized fades. |
