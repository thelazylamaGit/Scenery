# Compile-time checks for animation timing

**Status (2026-12-28): prototyped, worked, parked.** Nothing here has
shipped. The prototype is on the branch `prototype/typed-timing` (`5e23b30`,
from `bc91ce9`). The next section is what it found; the plan after that is
the one it started from, and is superseded where they differ.

## What the prototype found

Recommendation: adopt the timing types and the list macros; leave a spring
on a discrete property as a scene error. The goal is met at no measurable
cost at run time or in build time. What it costs is some `.into()`, more
names to learn, and later completion inside macros.

### Design

Plain wrappers over today's animation tree, with only the model `M` as a
parameter. No marker parameters and no `Springable` trait were needed.

| Type | From | Timing left to set |
| --- | --- | --- |
| `Change` | `x.to(..)`, `.back()` | `.over`, `.ease` or `.spring` |
| `AnimationGroup` | `chain`, `all`, `any`, `flow`, equation edits | `.over`, `.ease` |
| `WithDuration` | `.over` | `.ease` |
| `WithEase` | `.ease` | `.over` |
| `Preset` | `.into()` from any type here but `Cue` and `TimedEvent` | `.over`, `.ease`, each replacing the preset's own |
| `TimedEvent` | `event`, notes, samples | `.over`, its length |
| `Cue` | `wait`, `marker` | none |
| `Animation` | finished, `.set(..)`, `.delay(..)`, `.wait(..)` | none |

- `AnimationGroup`, because the canvas already has a `Group` object.
- `.back()` gives a `Change` after anything, so a return can always be timed
  or sprung. `.interrupt()` keeps the type it is called on.
- The rules are one table, `Stage` in `timing.rs`, which returns errors
  instead of panicking; the types are its compile-time view. A script can
  use the table directly.
- `.delay()` and `.wait()` make their own kind of chain (`Order::Padded`), so
  a preset can still replace the timing underneath one.
- `Animations` collects mixed kinds in a loop: `push` and `extend` convert.
- The macros must expand to `Into::into`, not `Animation::from`, or they
  fail inside a function taking `impl Into<Animation>`.

### Where it reads worse

`.into()` is needed to return a `Preset`, to return a partly timed value as
`Animation`, in `if` branches of different kinds, and to store one in an
`Option<Animation>`. Loops, and iterators whose closure returns one
`chain![..]`, need none.

`Preset` has two gaps. Timing one made from a bare wait or marker still
panics. If every child of its group sets its own timing, the caller's
`.over(..)` does nothing, as on any group today.

### Macros, not tuples

- A wrong item in a macro is underlined itself; in a tuple the whole tuple
  is. Tuples also need a fixed maximum length, and `nvidia_stock_follow` has
  a list of 19.
- rust-analyzer offers nothing right after a `.` inside a macro taking
  `$x:expr`, until one letter is typed. `vec![..]` does the same, and a
  fallback arm taking tokens didn't help. Tuples and code outside macros
  complete at once.

### Discrete properties keep the scene error

The branch `prototype/typed-timing-discrete` gives them a type without
`.spring`, in about 160 lines, by making the result of `Animate` an
associated type. rust-analyzer can't resolve that before the model is known,
so `.to(1.0).` offers no timing methods even for ordinary properties, which
defeats the purpose. Generic helpers also need another bound to call
`.over`, and signals and `Property` still decide at run time.

### Measurements

- Ten converted scenes paint the same display lists at 59 times each,
  including backward seeks.
- Building scenes: -0.7% to +0.4% instructions. Sampling and seeking: within
  0.12%. Every wrapper is 48 bytes, like `Animation`.
- Build times for `scenery_motiongfx` and `sorting`, clean or after an edit:
  no difference beyond noise.
- Not measured: a full build with dependencies, release binary size,
  allocation counts, and VS Code's own completion popup (rust-analyzer was
  asked directly).

### Taking it up again

The migration is about 95 files, +1,800 and -1,300 lines, mostly mechanical.
The branch has converted the crate, its tests and ten examples; the other
examples and `tests/extensions.rs` don't build on it.

1. If `main` has moved far, port instead of rebasing: bring over `timing.rs`,
   the macros and the edits to `animation.rs`, then run
   `scripts/typed-timing/convert_lists.py` (on the branch) over the rest. On
   the unconverted examples and tests it left 6 errors to fix by hand.
2. Settle what `compile` accepts. The prototype takes one animation, so a
   loop ends `scene.compile(chain(steps))`, and `compile([a, b])` gives a poor
   error. Proposed, not built: a small trait for `compile` alone, taking any
   animation, or an `Animations` list run in order, with a message saying to
   wrap the steps in `chain![..]`. Converting `Animations` into `Animation`
   instead would let `all![steps, x]` chain silently.
3. Drop `tuples.rs`, and decide whether to keep `trybuild` as a test
   dependency for the calls that mustn't compile (`tests/ui`).
4. Check completion again with `scripts/typed-timing/completions.py`; a newer
   rust-analyzer may remove the macro gap or the reason against discrete types.

# The original plan (2026-12-19)

Written as the next step on the [roadmap](authoring-refactor.md),
starting with a throwaway prototype. No public API has changed.
This revisits [the original decision to erase timing types early](authoring-redesign.md#6-errors).
The question is whether better diagnostics and completion justify changing how
authors compose mixed lists. Keep MotionGfx ordering, baking, interruption,
sampling and backward seeking intact.

## Recommendation

Prototype **small typed wrappers for authoring**. Keep the existing animation
tree behind them. Use inherent methods for single-use settings and a
`Springable` trait where generic code needs to ask for spring support.
Convert to one stored type when a group, a scene or a dynamic list accepts
the animation. Try both tuples and a small declarative macro for mixed
lists, and retain arrays, iterators and ordinary vectors.

Compare this with a second, smaller API that takes **one timing value at
construction** and keeps mixed arrays. Decide after migrating real scenes
in a prototype. Do not change the timetable of an existing scene as a side
effect of making it type-safe.

## What should fail, and when?

Today [Animation](../crates/scenery_motiongfx/src/animation.rs) stores a
node including its timing. Calling `.over()` twice replaces the first
duration. The same applies to easing. This is valid last-write-wins builder
behaviour. It is useful for presets, but it can hide mistakes.

- Reject repeated settings on the **same leg** if the typed prototype wins.
  Allow either order of duration and easing. The following should fail at
  the second call, with no second suggestion in rust-analyzer.

  ```rust
  equation.replace_all("n", "100").over(ms(900)).over(ms(500))
  ```

- Keep `.over(ms(500)).back().over(ms(800))` valid. The return is a new
  leg. Preserve `.interrupt()` before and after `.back()`.
- Reject springs combined with explicit tween timing in either order,
  repeated springs, timing a wait or marker, and springing a known
  discrete change, an instant set or a whole group.
- Keep validation of values and scene relationships in `try_compile`.
  Examples include invalid spring parameters, missing source selections,
  invalid LaTeX, overlapping property paths and duplicate markers.
  Preserve caller locations and aggregate independent errors.
- Treat `.over(Duration::ZERO)` as a duration value. A type checker can
  distinguish a dedicated `.set()` from a tween, but cannot generally tell
  whether an arbitrary duration expression evaluates to zero.

## Alternatives to generic typestate

| Design | What it buys | Cost |
| --- | --- | --- |
| Keep today's single type and add validation | Same source code and mixed arrays | Invalid methods still appear. A panic or scene error comes after Rust compilation. |
| Split waits, sets, groups and tweens into separate types | Hides methods that never apply to a kind | A tween returning the same type still accepts two durations. |
| Separate nominal stages, such as `Untimed`, `WithDuration` and `WithEase` | No marker parameters in signatures | Still typestate in substance. Duplicates methods as combinations grow. |
| Supply timing once at construction | Can preserve mixed arrays. An enum can make spring and tween mutually exclusive. Duplicate fields in a struct literal are Rust errors. | Changes fluent syntax. The returned value must have no ordinary timing setters. |
| Macro or lint checking method chains | Can flag obvious repetition without changing storage | Limited across helper calls and variables. A lint does not remove completion candidates. |
| Typed wrappers with independent duration and easing markers | Keeps fluent calls, either order and static capability checks | More concrete types, more inference work and conversions for mixed collections. |

For the same ordinary method call syntax, Rust needs the receiver's static
type or available bounds to change after the first call. A trait alone
cannot inspect an earlier call that returned `Self`. Consuming `self`
prevents reuse of the old value, but the returned value is still usable.

The alternative worth testing if exact array syntax matters most is a
single timing argument. For example, `replace_all_timed("n", "100",
TweenTiming { duration: Some(ms(900)), ..Default::default() })` could
return a finished animation. Accept a separate spring variant only at
continuous entry points. Keep the short methods for default timing.
Count the extra constructors this requires across the whole API.

## Proposed authoring model

Names and signatures below are sketches. Use a small number of categories
shared by all objects. Avoid a distinct type per node kind, closure or
preset.

| Result | Duration | Easing | Spring | Return |
| --- | --- | --- | --- | --- |
| Continuous tween | Once | Once | Before either setter | Fresh continuous leg |
| Discrete change | Once, to schedule the jump | No | No | Discrete leg |
| Instant set, including `set_latex` | No | No | No | Decide whether an instant restore is useful |
| Equation edit | Once | Once | On the edit's individual continuous tracks | Restore the previous equation |
| Group | Once as a child default | Once as a child default | No | Return affected properties together |
| Wait or marker | No | No | No | No |
| Event | Length only | No | No | No |
| Configured spring | No | No | No | Fresh continuous leg |

- Start with `Tween<M, D = Open, E = Open>` wrapping the existing description
  and `PhantomData`. Implement `over` only for `Tween<M, Open, E>` and
  `ease` only for `Tween<M, D, Open>`. The new value changes just that
  marker to `Used`. Preserve `#[must_use]` and `#[track_caller]`.
- Implement `Springable<M>` for an open continuous tween. Its output
  should preserve meaningful operations such as delay and return.
  Export the trait in the prelude. Use a trait for shared behaviour when
  generic helpers benefit, as with `Transformable`. Avoid one trait per
  setter unless a real generic use needs it.
- Keep concrete wrappers thin. Put timing mutations and lowering in
  shared code. The erased `Animation<M>` must **lose unrestricted timing
  setters** or conversion reopens invalid operations. Avoid `Deref` to a
  permissive builder. Keep the raw step constructor conservative.
- Preserve group defaults. A child with explicit timing wins over its
  parent. A group duration does not rescale a chain. A preset wanting
  caller overrides should supply fallback timing without consuming the
  caller's setters. Test this with [equation presets](../crates/scenery_motiongfx/src/canvas/math.rs).
  Keep `edit.duration()` and the current staged replacement proportions.
- Audit wrappers carefully. Today `.delay()` and `.wait()` create chains.
  A later group default must not silently overwrite a timed child.
  Test whether delay should preserve the child's capabilities and how
  `.children()` for layout, `.interrupt()` and nested returns propagate them.
  For mixed groups, avoid promising static checks that require knowing
  the property types of every dynamically supplied child.

### Carry the capability from the property

[Property](../crates/scenery_motiongfx/src/lib.rs) and
[Signal](../crates/scenery_motiongfx/src/signals.rs) currently choose
continuous or discrete interpolation at runtime. The same `f64` can be
either. Adding a bound on the value type would be insufficient.

Prototype an associated timing kind on [field markers](../crates/scenery_motiongfx/src/target.rs)
and [Animate's build path](../crates/scenery_motiongfx/src/animate.rs).
Carry it through field declarations, signals, selections, transform helpers
and custom steps. Check that `impl Animate<M, Value = f64>` in a helper
also exposes the required timing kind. Otherwise type erasure just moves
one layer earlier. For genuinely dynamic properties choose a conservative
API or a checked conversion that can fail. Do not expose an unchecked cast
to a springable tween.

## Composition and third-party authors

Mixed lists need a tuple or a conversion macro, since an array holds one
type. Keep timing errors on the original expressions and convert each
result once, in order.

A tuple is plain Rust, but has a maximum length set by how many sizes
implement the trait, and an error inside a long one can be hard to read:

```rust
chain((x.to(1.0), wait(s(1)), pop_in(dot)))
```

A macro has no length limit:

```rust
scene.compile(anims![
    wait(ms(300)),
    circle.fade_in().over(ms(500)),
    circle.scale().to(2.0).spring(spring),
    equation.morph_to(destination).over(ms(900)).back().over(ms(600)),
])
```

Keep arrays, iterators and loops available.

```rust
all([a.fade_in().over(ms(100)), b.fade_in().over(ms(250))])
flow(ms(40), letters.iter().map(|letter| letter.fade_in()))

let mut steps = Vec::new();
for item in items {
    steps.extend(anims![item.fade_in(), wait(ms(50))]);
}
scene.compile(steps)
```

- Arrays and iterator items need one concrete type, even if every element
  implements `Into<Animation<M>>`. A conditional returning two different
  stages needs explicit conversion inside each branch. For single mixed
  pushes use a plain `Vec<Animation<M>>` and `.push(step.into())`.
- Let `compile`, `try_compile`, `chain`, `all`, `any` and `flow` accept
  `IntoIterator` with items convertible to the stored animation. Test
  empty inputs, nested groups, long lists and inference with custom models.
  Keep group storage flat and stream top-level input into lowering.
- Prototype `anims!` using a fully qualified conversion to the stored
  animation. Forward `all!`, `chain!`, `any!` and `flow!` to their functions
  only where useful. Test renamed dependencies, trailing commas and
  rust-analyzer completion inside the macro. Compare tuples on the same
  scenes, including one nested deeply with a mistake in it, then choose.
  Defer a custom collection unless the pilot shows a concrete gap.
- Prefer standard `From` conversions for local wrappers. Check inference
  before adding a new conversion trait. Third-party helpers should return
  a named open type like `Tween<M>` or `Group<M>` when callers may configure
  it, or a finished `Animation<M>` when they may only compose it.
  Provide short canvas aliases for the default model. An opaque
  `impl Into<Animation<M>>` alone hides timing methods.
- Keep ordinary extension traits and free preset functions. Check
  [Pop](../examples/scenery_examples/examples/layout_children.rs)
  and the four equation `_with` methods. Their callbacks currently return
  concrete animations. Accept a convertible result so a preset can end
  with `chain(...)` without a final `.into()`. Check closure inference
  and caller locations. A trait does not remove the need to state its
  method signature unless a default body suffices.

## Evidence and migration budget

At Scenery `f2afd59`, a standalone Rust 1.100.0 probe using two marker
parameters, a spring trait, `From` and tagged iterator and pair impls
compiled a mixed tuple, homogeneous array, mapped range and loop-built
vector with explicit conversions. A second `.over()` and a spring after
easing failed with E0599. A mixed unconverted array failed with E0308.
This checked Rust's type rules only. The complete Scenery API and editor
completion still need a prototype.

A source scan at that revision counted the following candidate sites.
It excluded full-line comments and counted calls with literal arrays to
`compile`, `try_compile`, `chain`, `all` or `any`. The last column includes
files mentioning those calls, `.over`, `.ease`, `.spring`, `flow` or an
explicit `-> Animation` return. This is a review list. Some arrays are
homogeneous, and some method names may be unrelated.

| Directory | Literal array calls | Files with those calls | Files to inspect |
| --- | ---: | ---: | ---: |
| scenery_motiongfx/src | 52 | 6 | 18 |
| scenery_motiongfx/tests | 278 | 20 | 20 |
| scenery_examples/examples | 61 | 23 | 23 |

Budget **3–6 files and 150–350 lines** for a throwaway integration
prototype. A full migration might touch **40–80 files and 1,300–2,800
changed lines** including tests, examples and documentation. Re-estimate
using the prototype diff. Include doctests, benchmarks and other consumers
in the final audit. No MotionGfx core changes are planned.

## Cost and decision criteria

The benefit is earlier diagnostics and fewer misleading completions. The
cost is more public return types, potential long errors, more trait bounds,
and a source-breaking change for code storing animation results. Dynamic
composition remains possible by erasing completed descriptions. Adding
capability traits improves generic extension points but does not itself
make the runtime more dynamic.

Marker fields occupy zero bytes. Generic wrappers and macro expansions can
increase type checking, monomorphisation, binary size and rust-analyzer
work. The aim is unchanged sampling and no extra per-action allocations.
Measure before claiming either.

1. Compare representative authoring lines, explicit conversions, type
   annotations, compiler diagnostics and completion candidates. Include
   incomplete expressions in the editor with the correct Cargo features.
2. Record wrapper and node sizes, allocation counts, clean and incremental
   build timings, release binary size and completion latency on the same
   toolchain. Include a long group and a large loop.
3. Use [the callgrind harness](../scripts/callgrind/ab.sh) to compare
   setup and sampling separately against the same baseline. Keep seeking
   and rendering tests independent of performance measurements.

## Implementation checkpoints

- [x] Audit today's authoring boundary and check basic Rust type rules.
- [ ] Prototype both APIs in isolation. Include a continuous and discrete
  field of the same value type, a signal, a preset returning a group and
  a third-party extension on a custom model.
- [ ] Add compile-pass and compile-fail cases for the matrix. Check
  diagnostics and completions after each setter, including both orders,
  `.back()`, mixed composition, iterators, empty lists and loops.
- [ ] Convert a simple scene, `sorting` and a chart, and try one equation
  edit and one layout transition.
  Compare the diffs and measured costs. Choose whether duplicate setters
  justify strict markers or whether only incompatible operations need
  static rejection. Record that decision here before broad migration.
- [ ] If accepted, migrate the composition boundaries and property
  producers together. Keep the old runtime checks for dynamic paths.
  Document migration of explicit return types, callbacks and stored lists.
- [ ] Verify timing, marker and audio ordering, group defaults, spring
  settling, interruption, backward seeks, headless examples and frame
  equivalence. Run the Scenery verification matrix in [AGENTS.md](../AGENTS.md).
  Update the architecture record only after the new behaviour ships.

If mixed lists become noisy, basic helpers need complex generic signatures,
or compile costs outweigh the benefit, keep the existing storage API and
prefer the timing-value alternative. The renderer and core scheduler should
remain independent of this decision.
