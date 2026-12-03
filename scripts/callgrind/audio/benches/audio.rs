//! The same sound events, offline rendering and live callbacks across the split.
use gungraun::{library_benchmark, library_benchmark_group, main};
use std::hint::black_box;
use std::time::Duration;

#[cfg(not(feature = "integration"))]
use motiongfx_audio::{Mixer, Player, Sample, Score};
#[cfg(not(feature = "integration"))]
use motiongfx_authoring::{CompiledScene, Scene, chain, flow, wait};
#[cfg(feature = "integration")]
use scenery_motiongfx::audio::{Mixer, Player, Sample, Score};
#[cfg(feature = "integration")]
use scenery_motiongfx::{CompiledScene, Scene, chain, flow, wait};

fn scene() -> CompiledScene<()> {
    let sample = Sample::mono(48_000, vec![0.01; 480]);
    Scene::<()>::new().compile([chain([
        flow(
            Duration::from_millis(10),
            (0..100).map(|_| sample.play()),
        ),
        wait(Duration::from_millis(100)),
    ])])
}

#[cfg(not(feature = "integration"))]
fn collect(scene: &CompiledScene<()>) -> Score {
    Score::new(scene)
}
#[cfg(feature = "integration")]
fn collect(scene: &CompiledScene<()>) -> Score {
    scenery_motiongfx::audio::score(scene)
}

fn score() -> Score {
    collect(&scene())
}

fn player() -> (Player, Mixer) {
    Player::new(score(), 48_000)
}

#[library_benchmark(setup = scene)]
fn collect_score(
    scene: CompiledScene<()>,
) -> (CompiledScene<()>, Score) {
    let score = collect(black_box(&scene));
    (scene, score)
}

#[library_benchmark(setup = score)]
fn render(score: Score) -> (Score, Vec<f32>) {
    let out = score.render(black_box(48_000));
    (score, out)
}

#[library_benchmark(setup = player)]
fn live((mut player, mut mixer): (Player, Mixer)) -> (Player, Mixer) {
    let mut out = [0.0; 960];
    for frame in 0..120 {
        player.advance(
            Duration::from_millis(frame * 10),
            Duration::from_millis((frame + 1) * 10),
        );
        mixer.render(black_box(&mut out));
        black_box(&out);
    }
    (player, mixer)
}

library_benchmark_group!(name = audio; benchmarks = collect_score, render, live);
main!(library_benchmark_groups = audio);
