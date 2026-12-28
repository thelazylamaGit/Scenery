# Authoring roadmap

Updated 2026-12-28. What is next, what is waiting and what was dropped for
the authoring API in `scenery_motiongfx`.

The goal: declare each field once per target, and let an external author
ship a component, a preset or an animatable property without copying a
Scenery macro or importing a private module. MotionGfx stays the only
timeline and evaluator. Seeking, reactive reads, overlap errors and
existing timing keep working.

Related documents:

- [Current architecture](authoring-architecture.md) and the
  [extension guide](extensions.md) describe the shipped API.
- [Extension design](authoring-extensions.md) explains the field, target
  and selection design, with its measurements.
- [Animation typestate](animation-typestate.md) holds the prototype's
  results and the plan for typed timing.

## Parked: typed animation timing

Prototyped on 2026-12-28 and it works; not adopted yet. The
[results](animation-typestate.md#what-the-prototype-found) say what was
learnt, what is open and how to resume from the branch.

Give each kind of animation its own type, so an invalid call such as
`wait(s(1)).over(..)` or `chain([..]).spring(..)` doesn't compile and
autocomplete doesn't offer it. It changes the public API, so each scene
written before it is one more to convert.

- [x] Build a throwaway prototype outside the main tree. Cover a continuous
  field, a discrete field, a selection, an equation edit and a group. Use
  tuples and a macro for mixed lists, beside arrays, iterators and vectors.
- [x] Convert a simple scene, `sorting` and a chart. Compare the code,
  compiler errors, autocomplete and build times with today's.
- [ ] Agree on the design from that comparison and record it in the
  [typestate plan](animation-typestate.md).
- [ ] Migrate the library, examples, tests and docs together. The estimate
  is about 95 files, +1,800 and -1,300 lines, mostly by script.

Points the prototype was to settle (the last is still open):

- Field markers already say whether a field is continuous or discrete.
  Signals and runtime `Property` values don't, so they need a checked
  conversion or a runtime error.
- A preset whose caller overrides its duration must keep working.
- Whether a change can pick its own interpolation, such as
  `.interpolate::<I>()`. This doesn't block the rest.

## Known bug: inherited fill through a resolved ID

A selection without its own fill inherits the title's. `word.fill()`
follows the title, but `Target::new(id)` with an ID from
`ResolveTarget::resolve` doesn't. With the title animated from black to
white, a reader stayed black and a fill animation started from black. No
error is reported. A third-party wrapper that implements only `resolve`
should fail the same way, which is untested. Scenery and scenery_animation
always use the working route.

`resolve_read` and `resolve_animation` on `TextSelectionHandle` turn
inheritance on, so a route that skips them loses it. The proposed fix turns
it on where `Spawn` inserts canvas objects, since every selection starts
from a handle made there. `resolve_read` then no longer needs its `plan`
argument. Add failing tests for a reader, an animation and a wrapper first,
then compare compile-time instruction counts for scenes without text.

Fix it once an extension wraps a selection.

## Later, only if needed

| Work | Start it when |
| --- | --- |
| [Shared transform](#shared-transform-for-words-and-equation-parts) for objects, words and equation parts, with a generic target on `PropertyHandle` | A fourth type needs a transform, or an extension wraps a selection |
| [Text selection performance](#text-selection-performance) | A real scene shows selections are slow |
| Share fill and stroke implementations between shapes ([storage notes](timeline-improvements.md#fill-and-stroke-storage)) | A new shape makes the repetition costly |
| A derive for animatable fields on a user's own model struct | Two or more real models repeat the same code |
| Root forwarding for composite components | Several components repeat it |
| A simpler way to build prepared paths, or per-use equation edits | Downstream code repeats the setup |
| Renames: `descriptors!`, the private `properties!`, `Object`, `Source`, `BindingSource` | Any time; they change names only |

### Shared transform for words and equation parts

Tested and deferred. Objects, text selections and equation parts all store
a `Transform` and an `f64` opacity and differ only in how those are found.
Objects share one `Transformable` impl; the other two each repeat the
transform fields and forward six methods.

A temporary probe shared one implementation between all three:

- `PropertyHandle` gets `type Target<F: Field>` and `fn target<F>()`, so a
  handle chooses `Target` or `DeferredTarget`.
- `WorldObject<SelectionId, M>` and `WorldObject<EditPart, M>` for
  `Transform` and `f64` reach the stored values, so every type uses the
  node field markers.
- An opt-in trait without a model parameter, `HasTransform` in the probe,
  provides `position()` and the other fields as readable targets.
  `Transformable<M>` requires it and has one blanket impl.

It worked for a circle, a word, an equation preset, a wrapped word and a
downstream type on its own model, with seeks, `.map()` and overlap errors.
Speed was not measured. Scene authors would see no difference, the amount
of code stays about the same, and it needs a second public trait and a
breaking change. Fill can't follow the same pattern, since each shape
stores its own.

### Text selection performance

Ranges registered in source order skip the duplicate and parent scans.
Reversed and shuffled registration can lose that even without overlap.
Measure registration, first layout and remapping separately before
changing anything. Ideas, for text registration and layout only:

- Skip parent searches when a source has at most one distinct range.
- Keep the fast path for distinct ranges from one word or letter split,
  whatever order they are used in. Keep repeated queries on one ID.
- Find the selections covering a glyph by binary search when ranges are
  disjoint. Preserve multi-range clusters, bidirectional text and paint
  precedence.

## Dropped

| Proposal | Why |
| --- | --- |
| Put `.map()` on the readable trait | `Computed::new` already shares the work and `computed(source, f)` covers generic code. A trait method risks extra imports and worse closure inference |
| Share the "keep the first error" code for bindings | Tried: it saved no lines |
| Share the "skip if unchanged" code in `bindings.rs` | Three short copies in code that runs often; a helper gains little |
| Record inherited fill only for the reads that need it | The check costs one type test per dependency when compiling and nothing while sampling, and the bug above would remain |

## Done

The 5B numbers are used in [the extension design](authoring-extensions.md).
Earlier versions of this file in git hold each step's detail.

- **1–2. Extension contract.** Facade tests cover a component, an extension
  trait, an equation preset, a custom model and a custom step, using only
  public imports ([tests](../tests/extensions.rs)).
- **3. Field contract.** Each `Field` names its interpolation:
  `Continuous<I>` or `Discrete`.
- **4–4C. Lookup and text parts.** Selections resolve when first used.
  Text splits into words and letters as it is added.
- **5A. Stroke names.** `stroke_color` everywhere; `stroke(color, width)`
  stays as shorthand.
- **5B.1–5B.4. Declarations.** `properties!` replaced `object!`, `markers!`
  and `selection_fields!`. Selections read, bind and inherit fill like
  other objects, and `Fillable` covers shapes, components and selections.
- **5B.4b. Getters.** Group, Shadow, Layout and the shared node getters
  come from their field lists, with `#[custom_method]` for handwritten
  ones. `Transformable` is plain impls.
- **Review.** Chart lines check their sample order once instead of on every
  redraw ([measurements](charts.md)).

## Rules for this work

- Agree on a design, with examples, before implementing it.
- Redesign an incidental old API before adding a permanent exception.
- Add a macro only when it saves code and its expansion stays obvious.
- Require a real use for each new public trait.
- Never give the same storage two paths: bindings and overlap checks
  identify a property by its subject, source type and path.
- Keep object builder inputs replaceable, so a style can be applied and
  then overridden. Only animation timing becomes single-use.
- Change `scenery_2d` only for a storage or painting need that several
  consumers share, and keep MotionGfx out of the engine crates.
- Measure with the [callgrind harness](../scripts/callgrind/ab.sh) before
  claiming a speedup. [AGENTS.md](../AGENTS.md) lists the checks to run,
  plus `cargo check --manifest-path ../scenery_animation/Cargo.toml`.
