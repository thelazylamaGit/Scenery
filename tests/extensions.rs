//! A library consumer using only the scenery facade.
use scenery::authoring::{
    self, CompileContext, Continuous, DeferredTarget, Discrete,
    Field, ResolveTarget, Step, Target, Timing, World, WorldObject,
};
use scenery::motiongfx::{
    path,
    prelude::{Interpolation, Path as FieldPath, TrackFragment},
};
use scenery::prelude::*;

struct Badge {
    dot: Handle<Circle>,
    label: Handle<Text>,
}

fn badge(label: &'static str) -> impl Component<Output = Badge> {
    component(Group::new(), move |scene, _| {
        let (dot, label) =
            scene.add((Circle::new(20.), Text::new(label)));
        Badge { dot, label }
    })
}

trait Pop {
    fn pop(self) -> Animation;
}

impl<T: Node2d> Pop for Handle<T> {
    fn pop(self) -> Animation {
        self.scale().from(0.).over(ms(100)).ease(ease::linear)
    }
}

#[test]
fn component_handles_work_with_local_traits() {
    let mut scene = Scene::new();
    let badge = scene.add(badge("Go"));
    let mut movie =
        scene.compile([all([badge.dot.pop(), badge.label.pop()])]);
    for t in [100, 0, 50] {
        movie.sample(ms(t));
        assert_eq!(movie[badge.dot.scale()], t as f64 / 100.);
        assert_eq!(
            movie[badge.label.scale()],
            movie[badge.dot.scale()]
        );
    }
}

#[test]
fn direct_and_mapped_inputs_follow_a_bound_radius_across_seeks() {
    let mut scene = Scene::new();
    // This crate also implements Interpolation<Logarithmic> for f64.
    let radius = Signal::new::<()>(10.0);
    let source = scene.add(Circle::new(&radius));
    let ring = scene.add(
        Circle::new(source.radius())
            .stroke(BLUE, source.radius().map(|r| r / 5.0)),
    );
    let marker = scene.add(Circle::new(2.0));
    scene.bind(marker.position_x(), ring.radius(), |r| r + 2.0);

    let mut movie = scene
        .compile([radius.to(30.0).over(ms(100)).ease(ease::linear)]);
    for (time, expected) in
        [(100, 30.), (0, 10.), (50, 20.), (100, 30.)]
    {
        movie.sample(ms(time));
        assert_eq!(movie[ring.radius()], expected);
        assert_eq!(movie[ring.stroke_width()], expected / 5.0);
        assert_eq!(movie[marker.radius()], 2.0);
        assert_eq!(movie[marker.position_x()], expected + 2.0);
    }
}

fn match_outline<F: Fillable, S: Strokable>(
    scene: &mut Scene,
    swatch: Handle<F>,
    shape: Handle<S>,
) {
    scene.bind(shape.stroke(), swatch.fill(), std::convert::identity);
    scene.bind(shape.stroke_width(), swatch.scale(), |scale| {
        2.0 * scale
    });
}

#[test]
fn generic_outline_bindings_follow_another_shape_across_seeks() {
    let mut scene = Scene::new();
    let swatch = scene.add(Circle::new(10.0).fill(BLUE));
    let card = scene.add(Rectangle::new(80.0, 40.0));
    match_outline(&mut scene, swatch, card);

    let mut movie = scene.compile([all([
        swatch.scale().to(3.0).over(ms(100)).ease(ease::linear),
        chain([wait(ms(50)), swatch.fill().set(YELLOW)]),
    ])]);
    for (time, color, width) in [
        (100, YELLOW, 6.0),
        (0, BLUE, 2.0),
        (50, YELLOW, 4.0),
        (25, BLUE, 3.0),
        (100, YELLOW, 6.0),
    ] {
        movie.sample(ms(time));
        assert_eq!(movie[card.stroke()], color);
        assert_eq!(movie[card.stroke_width()], width);
    }
}

#[cfg(feature = "math")]
fn slide(edit: Replacement) -> Animation {
    all([
        edit.outgoing().position_x().to(-20.),
        edit.reflow(),
        edit.incoming().position_x().from(20.),
    ])
}

#[cfg(feature = "math")]
#[test]
fn one_preset_serves_both_replacement_modes() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("x+x"));
    let mut movie = scene.compile([
        eq.replace_with("x", "y", slide).over(ms(100)),
        eq.replace_all_with("y", "z", slide).over(ms(100)),
    ]);
    for t in [200, 50, 150] {
        movie.sample(ms(t));
    }
}

#[derive(Clone, Default)]
struct Meter {
    level: f64,
    frequency: f64,
    mode: f64,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
struct Id;

impl WorldObject<Id, Meter> for Meter {
    fn get(world: &World<Meter>, _: Id) -> Option<&Self> {
        Some(world.model())
    }
    fn get_mut(world: &mut World<Meter>, _: Id) -> Option<&mut Self> {
        Some(world.model_mut())
    }
}

struct Level;
impl Field for Level {
    type State = Meter;
    type Value = f64;
    type Behaviour = Continuous;

    fn path() -> FieldPath<Meter, f64> {
        path!(Meter.level)
    }
}

struct Mode;
impl Field for Mode {
    type State = Meter;
    type Value = f64;
    type Behaviour = Discrete;

    fn path() -> FieldPath<Meter, f64> {
        path!(Meter.mode)
    }
}

struct Logarithmic;
impl Interpolation<Logarithmic> for f64 {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        a * (b / a).powf(f64::from(t))
    }
}

struct Frequency;
impl Field for Frequency {
    type State = Meter;
    type Value = f64;
    type Behaviour = Continuous<Logarithmic>;

    fn path() -> FieldPath<Meter, f64> {
        path!(Meter.frequency)
    }
}

const LEVEL: Target<Id, Level> = Target::new(Id);
const MODE: Target<Id, Mode> = Target::new(Id);
const FREQUENCY: Target<Id, Frequency> = Target::new(Id);

#[test]
fn typed_targets_store_only_the_subject_id() {
    assert_eq!(size_of::<Target<u32, Frequency>>(), size_of::<u32>());
    assert_eq!(size_of::<Target<u64, Mode>>(), size_of::<u64>());
}

#[test]
fn numeric_fields_keep_their_own_interpolation_across_seeks() {
    let mut scene = authoring::Scene::with_model(Meter {
        level: 1.,
        frequency: 1.,
        mode: 1.,
    });
    scene.defaults(ms(100), ease::linear);
    let mut movie = scene.compile([all([
        LEVEL.to(100.),
        FREQUENCY.to(100.),
        MODE.to(100.),
    ])]);
    for (time, linear, geometric, mode) in [
        (100, 100., 100., 100.),
        (50, 50.5, 10., 1.),
        (0, 1., 1., 1.),
        (50, 50.5, 10., 1.),
    ] {
        movie.sample(ms(time));
        assert_eq!(movie[LEVEL], linear);
        assert!((movie[FREQUENCY] - geometric).abs() < 1e-10);
        assert_eq!(movie[MODE], mode);
    }
}

// A consumer can supply a lookup without implementing a custom Step.
#[derive(Clone, Copy)]
struct MeterByName(&'static str);

impl ResolveTarget<Meter> for MeterByName {
    type Id = Id;
    type Error = std::io::Error;

    fn resolve(
        &self,
        context: &mut CompileContext<'_, Meter>,
    ) -> Result<Id, Self::Error> {
        if self.0 != "main" {
            return Err(std::io::Error::other(self.0));
        }
        let slot = context.cache::<Option<Id>>();
        Ok(*slot.get_or_insert(Id))
    }
}

#[test]
fn deferred_fields_keep_their_behaviour_and_drive_registered_bindings()
 {
    let mut scene = authoring::Scene::with_model(Meter {
        frequency: 1.,
        ..Meter::default()
    });
    scene.defaults(ms(100), ease::linear);
    scene.bind(LEVEL, FREQUENCY, |value| value * 2.);
    let frequency =
        DeferredTarget::<_, Frequency>::new(MeterByName("main"));
    let mode = DeferredTarget::<_, Mode>::new(MeterByName("main"));
    let _unused =
        DeferredTarget::<_, Level>::new(MeterByName("missing"))
            .to(5.);
    let mut movie =
        scene.compile([all([frequency.to(100.), mode.to(1.)])]);
    for (t, level, mode) in
        [(100, 200., 1.), (0, 2., 0.), (50, 20., 0.)]
    {
        movie.sample(ms(t));
        assert!((movie[LEVEL] - level).abs() < 1e-10);
        assert_eq!(movie[MODE], mode);
    }
}

#[test]
fn deferred_and_direct_writes_share_one_identity() {
    let field = DeferredTarget::<_, Level>::new(MeterByName("main"));
    let Err(authoring::CompileError::Animation(errors)) =
        authoring::Scene::<Meter>::new()
            .try_compile([all([field.to(1.), LEVEL.to(2.)])])
    else {
        panic!("expected overlapping writes")
    };
    assert!(matches!(
        errors[0].kind,
        authoring::AnimationErrorKind::Overlap { .. }
    ));
}

#[test]
fn a_failed_lookup_retains_the_error_and_animation_site() {
    let field =
        DeferredTarget::<_, Level>::new(MeterByName("unknown"));
    let line = line!() + 1;
    let change = field.offset(1.);
    let Err(authoring::CompileError::Animation(errors)) =
        authoring::Scene::<Meter>::new().try_compile([change])
    else {
        panic!("expected a failed lookup")
    };
    let authoring::AnimationErrorKind::Target(error) =
        &errors[0].kind
    else {
        panic!("expected a target error");
    };
    assert_eq!(errors[0].location.line(), line);
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().to_string(),
        "unknown"
    );
}

#[test]
fn deferred_meter_binding_reads_a_direct_animation() {
    let mut scene = authoring::Scene::<Meter>::new();
    scene.defaults(ms(100), ease::linear);
    scene.bind_deferred(|bindings| {
        let meter = MeterByName("main");
        let level = bindings
            .resolve(DeferredTarget::<_, Level>::new(meter))?;
        let mode = bindings
            .resolve(DeferredTarget::<_, Mode>::new(meter))?;
        bindings.bind(mode, level.map(|v| v * 2.), |v| v + 1.);
        Ok(())
    });
    let mut movie = scene.compile([LEVEL.to(10.)]);
    for (t, mode) in [(50, 11.), (100, 21.), (0, 1.), (50, 11.)] {
        movie.sample(ms(t));
        assert_eq!(movie[MODE], mode);
    }
}

#[test]
fn deferred_lookup_runs_only_during_compilation() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Counted(Arc<AtomicUsize>);
    impl ResolveTarget<Meter> for Counted {
        type Id = Id;
        type Error = std::convert::Infallible;

        fn resolve(
            &self,
            _: &mut CompileContext<'_, Meter>,
        ) -> Result<Id, Self::Error> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(Id)
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let field =
        DeferredTarget::<_, Level>::new(Counted(calls.clone()));
    let mut scene = authoring::Scene::<Meter>::new();
    scene.bind_deferred(move |bindings| {
        let source = bindings.resolve(field)?;
        bindings.bind(MODE, source, |v| v);
        Ok(())
    });
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let mut movie = scene.compile([LEVEL.to(1.).over(ms(100))]);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    for t in [100, 0, 50, 50, 0] {
        movie.sample(ms(t));
        assert_eq!(movie[MODE], movie[LEVEL]);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

struct Raise(f64);
impl Step<Meter> for Raise {
    fn lower(
        &self,
        context: &mut CompileContext<'_, Meter>,
        timing: &Timing,
    ) -> TrackFragment {
        let amount = self.0;
        authoring::lower_fallible_change(
            context,
            LEVEL.property(),
            move |level| {
                if amount < 0. {
                    return Err(std::io::Error::other(
                        "negative increment",
                    ));
                }
                Ok(level + amount)
            },
            timing,
        )
    }
}

#[test]
fn custom_step_drives_a_discrete_binding() {
    let mut scene = authoring::Scene::<Meter>::new();
    scene.bind(
        MODE,
        LEVEL,
        |value| if value >= 5. { 1. } else { 0. },
    );
    let mut movie =
        scene.compile([authoring::Animation::from_step(Raise(10.))
            .over(ms(100))
            .ease(ease::linear)]);
    for (t, level, mode) in
        [(100, 10., 1.), (0, 0., 0.), (50, 5., 1.)]
    {
        movie.sample(ms(t));
        assert_eq!(movie[LEVEL], level);
        assert_eq!(movie[MODE], mode);
    }
}

#[test]
fn invalid_increment_points_to_the_author() {
    let line = line!() + 1;
    let step = authoring::Animation::from_step(Raise(-1.));
    let Err(authoring::CompileError::Animation(errors)) =
        authoring::Scene::<Meter>::new().try_compile([step])
    else {
        panic!("expected an invalid increment");
    };
    assert_eq!(errors[0].location.line(), line);
    assert_eq!(errors[0].location.file(), file!());
    assert!(errors[0].to_string().contains("negative increment"));
}

#[cfg(feature = "math")]
#[test]
fn an_edit_cannot_write_position_and_its_axis_together() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("x"));
    let edit = eq.replace_with("x", "y", |edit| {
        let part = edit.incoming();
        all([part.shift(1., 2.), part.shift_x(3.), edit.reflow()])
    });
    let Err(authoring::CompileError::Animation(errors)) =
        scene.try_compile([edit])
    else {
        panic!("expected overlapping edit fields");
    };
    assert!(matches!(
        errors[0].kind,
        authoring::AnimationErrorKind::Overlap { .. }
    ));
}

#[test]
fn discrete_numbers_switch_at_the_authored_instant() {
    let scene = authoring::Scene::<Meter>::new();
    let mut movie = scene.compile([wait(ms(100)), MODE.set(2.)]);
    for (t, mode) in [(100, 2.), (99, 0.), (100, 2.)] {
        movie.sample(ms(t));
        assert_eq!(movie[MODE], mode);
    }
}
