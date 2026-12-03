//! Direct sound triggering and neutral scores have no animation dependency.
use scenery_audio::{
    Controller, PlayError, Sample, Score, SoundEvent,
};
use std::time::Duration;

const RATE: u32 = 48_000;

#[test]
fn a_simulation_can_trigger_overlapping_samples_without_a_scene() {
    let sample = Sample::mono(RATE, vec![0.1; 4800]);
    let (mut controller, mut mixer) = Controller::new(RATE);
    controller.play(&sample.sound()).unwrap();
    controller.play(&sample.gain(2.0).sound()).unwrap();
    let mut out = [0.0; 128];
    mixer.render(&mut out);
    assert!(out.iter().all(|&s| (s - 0.3).abs() < 1e-6));
    assert_eq!(controller.frame(), 64);
}

#[test]
fn scheduled_sounds_start_and_release_at_exact_frames() {
    let sample = Sample::mono(RATE, vec![0.25; 4800]);
    let (mut controller, mut mixer) = Controller::new(RATE);
    controller.schedule_at(&sample.sound(), 37..47).unwrap();
    let mut out = [0.0; 128];
    mixer.render(&mut out);
    assert!(out[..74].iter().all(|&s| s == 0.0));
    assert!(out[74..94].iter().all(|&s| s == 0.25));
    assert!(out[96] < 0.25);
}

#[test]
fn stop_and_retrigger_work_without_a_timeline() {
    let sample = Sample::mono(RATE, vec![0.25; 4800]);
    let (mut controller, mut mixer) = Controller::new(RATE);
    controller.play(&sample.sound()).unwrap();
    let mut out = [0.0; 1024];
    mixer.render(&mut out);
    controller.stop_all();
    mixer.render(&mut out);
    assert_eq!(*out.last().unwrap(), 0.0);
    controller.play(&sample.sound()).unwrap();
    mixer.render(&mut out);
    assert_eq!(out[0], 0.25);
    controller.collect_finished();
}

#[test]
fn full_submission_queues_report_backpressure() {
    let sample = Sample::mono(RATE, vec![0.1; 64]);
    let sound = sample.sound();
    let (mut controller, _mixer) = Controller::new(RATE);
    for _ in 0..1024 {
        controller.play(&sound).unwrap();
    }
    assert_eq!(controller.play(&sound), Err(PlayError::QueueFull));
}

#[test]
fn a_stop_retries_after_a_full_queue_without_blocking() {
    let sample = Sample::mono(RATE, vec![0.1; 4800]);
    let sound = sample.sound();
    let (mut controller, mut mixer) = Controller::new(RATE);
    for _ in 0..1024 {
        controller.play(&sound).unwrap();
    }
    controller.stop_all();
    let mut out = [0.0; 1024];
    mixer.render(&mut out);
    controller.collect_finished();
    mixer.render(&mut out);
    assert!(out[480..].iter().all(|&s| s == 0.0));
    controller.play(&sound).unwrap();
    mixer.render(&mut out);
    assert_eq!(out[0], 0.1);
}

#[test]
fn a_release_before_the_start_is_reported_before_submission() {
    let sample = Sample::mono(RATE, vec![0.1; 64]);
    let (mut controller, mut mixer) = Controller::new(RATE);
    let backwards = std::ops::Range { start: 10, end: 5 };
    assert_eq!(
        controller.schedule_at(&sample.sound(), backwards),
        Err(PlayError::InvalidTime),
    );
    let mut out = [0.0; 128];
    mixer.render(&mut out);
    assert!(out.iter().all(|&s| s == 0.0));
}

#[test]
fn a_neutral_score_renders_ordered_events_and_preserves_silent_time()
{
    let sample = Sample::mono(RATE, vec![0.25; 480]);
    let at = Duration::from_millis(10);
    let length = sample.duration();
    let score = Score::new(
        Duration::from_millis(100),
        [
            SoundEvent::new(
                Duration::ZERO,
                length,
                sample.gain(2.0).sound(),
            ),
            SoundEvent::new(at, length, sample.sound()),
        ],
    );
    let out = score.render(RATE);
    assert_eq!(out[0], 0.5);
    assert_eq!(out[960], 0.25);
    assert!(out.len() >= 9600);
    assert!(out[2 * 2000..].iter().all(|&s| s == 0.0));
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "start order")]
fn out_of_order_score_events_are_reported_in_debug_builds() {
    let sample = Sample::mono(RATE, vec![0.25; 480]);
    let length = sample.duration();
    let _ = Score::new(
        Duration::from_millis(100),
        [
            SoundEvent::new(
                Duration::from_millis(10),
                length,
                sample.sound(),
            ),
            SoundEvent::new(Duration::ZERO, length, sample.sound()),
        ],
    );
}
