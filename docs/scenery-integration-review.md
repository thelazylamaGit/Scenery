# Rust review: authoring and audio extraction

Reviewed the migration as library code (edition 2024, no explicit MSRV):
new audio/controller APIs, timeline adapters, authoring preparation changes,
inline-input prototype and core queue comparator. Applied `rust-review` and
`rust-best-practices`. Package tests, doctests, strict clippy, rustfmt and
library documentation passed. Pedantic clippy was also inspected; it reports
existing numeric casts, exact float comparisons, size/style suggestions and
long preparation functions. No lint suppressions were added. No outstanding
must-fix finding was identified in this scope; graphics migration is pending.

## Must fix

None outstanding. Stable start ordering for neutral scores is explicit in
`crates/scenery_audio/src/score.rs` (`Score::new`), since it can receive
unordered events unlike the old compiled-scene-only constructor. Equal starts
retain input order. The direct score test covers unordered input and silence.

## Should fix

### 1. Callback destruction guarantee overstated (fixed)

**Location:** `crates/scenery_audio/src/controller.rs`, `Mixer` documentation;
`crates/scenery_audio/README.md`; `docs/audio.md`.

**Rule:** Rust API Guidelines C-CRATE-DOC; rust-review section 3, documentation
and correctness: document observable behavior and its limits.

**Problem:** the original audio documentation promised the callback never
frees. A full finished-voice queue drops excess voices on that thread.

**Fix:** document the actual preserved fallback rather than promising a
stronger callback contract:

```rust
/// Finished voices normally return to the controller for destruction;
/// if that queue fills, excess voices are dropped on the audio thread.
```

No engine behavior was changed to support the stronger claim.

## Consider

### 2. Audio extraction has small measured costs

**Location:** `crates/scenery_audio/src/score.rs`, `Score::new`;
`crates/scenery_motiongfx/src/audio/player.rs`, `Player::advance`.

**Rule:** rust-best-practices section 1, only add abstractions that pay for
themselves; repository measurement rule in AGENTS.md.

**Trade-off:** independent audio requires neutral data and a public controller.
Score setup adds a stable start sort. On the measured 100-sample workload,
construction is +2,866 instructions, offline rendering +0.487%, and live
advance/mixing +0.705% versus `0f19f48`. Most rendering growth is attributed
to unchanged engine code. These are recorded costs, not noise, and do not
establish performance for synths, decoding or other workloads.

**Possible future fix:** if score setup becomes material, introduce a clearly
specified constructor for already sorted events, with validation; do not add
a boolean flag or depend on private layout tricks. No such speculative API
was added here. The authoring cases independently improve in every measured
case; the future graphics port still needs its own measurements.

## What's already good

- Resource clones retain shared immutable samples/fonts/patch factories for
  distinct voices or compiled events. No new clone exists solely to resolve
  a borrow. The temporary writer index borrows property keys and preserves
  deterministic registration order; it adds no per-frame data structure.
- New direct submission borrows `&Sound`, reports bounded-queue backpressure
  through a typed error, checks release-frame overflow and retries a pending
  stop. Tests cover exact starts, releases, saturation, stop recovery and
  retriggering without an animation scene.
- Backend features are additive and individually checked. MotionGfx events,
  scene collection and seeking live in the integration; `scenery_audio`'s
  manifest has no MotionGfx dependency.
- The comparator optimization is verified against the original ordering,
  including maximum durations, while randomized queue and binding tests
  retain independent reference scans. The prototype tests inline and borrowed
  computed inputs with backward seeks instead of exposing a partial public API.

No window was visually checked and audio was not heard. Existing workspace
lint configuration is inherited by both new crates.
