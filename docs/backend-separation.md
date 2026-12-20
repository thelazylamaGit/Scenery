# Shared authoring scene and renderer separation

Status: implemented 2026-11-13. [architecture.md](authoring-architecture.md) records the
current APIs, rationale and future options.

## Boundaries

| Responsibility | Owner |
| --- | --- |
| Actions, timelines, interpolation, baking, sampling | Existing `motiongfx` |
| Shared Scene/CompiledScene lifecycle, registration/property preparation, signals/computations, native binding/update execution | `scenery_motiongfx` |
| 2D state/storage, geometry, attachments, 2D camera semantics | `scenery_2d` |
| 2D shape builders/handles, styles, field targets | `scenery_motiongfx::canvas` |
| Font shaping/layout, glyph/source mappings and bounds | `scenery_text` |
| Display list and Vello command recording | `scenery_render` |
| Painting sampled objects into a sink, and its caches | `scenery_2d` (`Painter`); `scenery_motiongfx::canvas` (`Painter` updates and paints a compiled scene; `PaintedScene` is the scene as a `Movie`) |
| What a player shows: duration, background, painting at a time | `scenery_render` (`Movie`, `View`) |
| Native window/surface/clock/controls, for any `Movie` | `scenery_player`, `zgui_editor` |
| Serialized documents, named registries and compilation | Existing `motiongfx_scene`, distinct from live authoring |

No new state crate, timeline, ECS, 3D engine, scripting VM or compositor was
introduced. The existing Bevy integration retains its native component/asset
model; it has not yet been adapted to these portable 2D objects.

## Shared contracts

`Scene<M>` and `CompiledScene<M>` own the one authoring/sampling implementation.
`World<M>` contains the chosen model, scene-local signal storage and sampled
time. Model-owned typed IDs permit adapters to implement
`WorldObject<ModelId, M>` for their object types across crate boundaries;
authoring's blanket impl provides the core `SubjectSource` from it.
A composite model contains multiple stores and supplies their accessors.
No per-sample type map chooses the store.

`scenery_2d::Insert<Scene<M>>` registers objects/components. `ObjectDefinition<T, M>` holds
common descriptor/property registration. `Input<M, T>` supplies generic source
preparation. The 2D crate wraps these in local `Object<T, M>` / `Input<T, M>`
types to provide inherent shape setters and geometry conversions legally under
Rust's coherence/orphan rules. There is one binding evaluator and timeline.

Advanced adapters now target `Source<World<Canvas>>` rather than the old
concrete `Source<Canvas>` world. The standalone
`BindingPlan<W>` API remains available for integrations using their own worlds.

The 2D `Scene` / `CompiledScene` convenience aliases use `Canvas`. A composite
model implements `Model2d` and uses `scenery_motiongfx::Scene<MyModels>`.
Its 2D objects can share signals, computed relationships and scheduled changes
with other models. Source types usually infer the model from `scene.add`;
a completely detached descriptor may need an explicit `Object<Circle>` type.

`scene.bind_mut` writers are built through `BindMutTargets<M>`. Safe borrowing
of concrete storage stays in model adapters. The optional
`BindMutStorage`/`BindMutHandle` contracts provide generic tuple/array
targets; the current 2D collection adapter targets `Canvas`. Composite targets
require their own safe borrowing adapter or specific `BindMutTargets`
implementation. There is no implicit mixed-store aliasing scheme.

Reads index the compiled scene (`compiled[handle]`); cameras are ordinary
node objects added with `scene.add` or `scene.add_to`, and the background is set through authoring's
`Background` model trait, so no 2D extension traits on the shared lifecycle
types remain. Handles retain the pre-existing scene
identity limitation: do not mix handles from different scenes.

## Sampling and rendering

Finalization validates the native binding plan, bakes relative action targets,
and samples time zero. Baking does not precompute procedural frames. Sampling
still applies the existing core timeline, evaluates prepared native bindings,
then runs callbacks in registration order. Standalone signals, `.map`,
`computed`, `computed!`, partial styles and typed tips retain their semantics.

`scenery_2d::Painter` consumes an updated world and paints it into a
`scenery_render::Sink`. It owns path traces and triangle outlines; text
layout belongs to the world's text rows. These no longer live in model
subjects or shared finalization. Built-in authoring field targets store IDs and
zero-sized field markers; they expand to ordinary properties during preparation.
Object handles now hold a single ID and expose getter methods such as
`position()`/`position_x()` that materialize only the requested typed target.
Builders still accept fixed/signal/computed inputs. Relative helpers and
`.to(value)` changes share the authoring `.spring(settings)` timing modifier;
neither introduces a new playback evaluator.
Deferred selection registration uses CompileContext memoization that is dropped
before playback. The painter caches glyph paint-span associations separately
from layout and animated paint. Rendering still records normal Vello commands.
The native host samples the shared animation, paints it, then encodes the list.
The background remains a renderer clear/base color, independent of the camera.

`scenery_render` knows nothing of MotionGfx: it holds what a frame draws, not
objects, scenes or signals, which are imported from `scenery_motiongfx` so
each type has one public path. Existing low-level demos remain explicit host
and renderer extension examples.

This split adds static type boundaries and construction adapters. It adds no
new per-sample scheduler, scene-description traversal, graph sorting or model
registry lookup. Native bindings, callbacks, interpolation and renderer commands
retain their ordinary costs. No frame-time, compile-time or binary-size
improvement has been benchmarked or claimed.

## Validation

- Headless authoring tests compose two independent test model adapters with
  shared sources, one timeline, parallel actions, waits, callbacks, validation
  errors and backward seeks.
- A headless `scenery_motiongfx` test (`canvas_composite_model.rs`) combines
  actual Circle builders with a second model; a computed relationship crosses the stores in both directions
  on the same schedule, including backward seeking.
- Existing Vello tests retain core-equivalence, command-output comparisons,
  source/callback behavior, style overrides, geometry/cache and camera checks.
- Example builds and host playback tests cover the migrated native integration.
- Dependency trees verify authoring and the 2D model have no Vello/Winit/GPU
  dependency. Geometry/colors come directly from Kurbo/Peniko.

Run the affected tests, doctests, Clippy and formatting commands in AGENTS.md.
Headless checks are not visual window validation.

## Standalone world (phase 8)

`scenery_2d` provides the storage and Painter the examples use. It depends on `scenery_text` and `scenery_render`,
with no MotionGfx dependency, including `motiongfx_interp`. Text layout and
selection-span mapping belong to its text rows and are refreshed by
`World::update`; the font system is allocated only when needed. The painter
reads that layout and emits glyph runs with per-glyph colours and transforms,
and an optional outline pass. Backend recorders split runs as required by
their glyph APIs. See [scenery-2d.md](scenery-2d.md) for decisions and counts.

The examples author with `scenery_motiongfx::canvas` on this world and reach
the hosts through `canvas::PaintedScene`. The player and editor play any `Movie` and depend on no MotionGfx
crate. The planned
audio boundary is audited in [scenery-audio-audit.md](scenery-audio-audit.md).

## Later mixed rendering

A future 3D model can share the same authoring lifecycle and core timeline.
Renderer composition remains separate work: transparent overlays, 2D textures
on 3D planes, depth-aware mesh rendering and custom GPU effects have different
requirements. The existing host renders Vello into a texture but is not a
multipass compositor. Share device/queue and define texture formats, alpha,
depth and pass ordering when that concrete integration is implemented.

Renderer replacement depends on feature support. Define capabilities, fallbacks
or errors rather than silently discarding unsupported effects. A rendered 2D
texture does not automatically gain per-object depth or lighting. Bevy and a
browser/Wasm host need real adapters and testing; these are not implied by the
crate split alone.

## Audio extraction

`scenery_audio` now owns resources, direct sound triggering, neutral timed scores,
clock-driven playback (`Player`), voices, mixing and CPAL device output.
`scenery_motiongfx::audio` converts sounds to authoring events and collects a
compiled scene's `score`; the hosts take that score through
`Window::audio(score)`. See
[migration status and measurements](scenery-integration.md).

## Repository split

The engine crates were developed in the MotionGfx fork and moved here after
its commit `2867adc`; the authoring integration, the examples and these
docs followed after `22b639e`. Their earlier history is in
[the fork](https://github.com/thelazylamaGit/motiongfx). Dependencies run one
way, from this repository to MotionGfx:

| Scenery | MotionGfx fork |
| --- | --- |
| `scenery_text`, `scenery_2d`, `scenery_audio`, `scenery_render`, `scenery_render_vello`, `scenery_render_vello_common`, `scenery_render_vello_cpu`, `scenery_render_vello_gpu`, `scenery_render_wgpu`, `scenery_present`, `scenery_ui`, `scenery_ui_winit`, `scenery_player`, `zgui_editor`, `scenery_motiongfx`, `motiongfx_2d`, `scenery_examples` | `motiongfx`, `motiongfx_interp`, `peniko_motiongfx`, `motiongfx_scene`, the Bevy crates |

The fork carries only core changes, each offerable upstream. Only the
crates named for MotionGfx and the examples depend on it;
`scenery_render`'s independence test checks the rest.
