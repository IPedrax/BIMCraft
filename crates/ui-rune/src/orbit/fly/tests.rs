use bimcraft_core::view3d::Camera;

use super::*;

fn camera() -> Camera {
    Camera::at([0.0, -10_000.0, 1_600.0], [0.0, 0.0, 1_600.0], 35.0, 800, 600)
}

#[test]
fn the_fly_keys_are_held_from_their_press_to_their_release_in_either_case() {
    let mut h = Held::default();
    assert_eq!(h.keys(), Keys::default());
    assert!(h.press('w', true) && h.press('D', true) && h.press('q', true));
    assert_eq!(h.keys(), Keys { ahead: 1.0, aside: 1.0, rise: 1.0, boost: false });
    assert!(h.press('S', true), "S with W held cancels it");
    assert_eq!(h.keys().ahead, 0.0);
    assert!(h.press('w', false) && h.press('s', false) && h.press('A', true));
    assert_eq!(h.keys(), Keys { ahead: 0.0, aside: 0.0, rise: 1.0, boost: false }, "A and D cancel, Q still held");
    assert!(!h.press('x', true) && !h.press('1', true), "other keys are not its");
    h.boost = true;
    assert!(h.keys().boost && h.keys().moving());
}

#[test]
fn a_step_flies_forward_by_the_speed_for_the_time_and_no_further_than_a_slow_frame() {
    let (cam, fly) = (camera(), Fly { speed: 2_000.0 });
    let ahead = Keys { ahead: 1.0, ..Keys::default() };
    let moved = step(cam, fly, ahead, (0.0, 0.0), 0.01);
    let dist = |a: Camera, b: Camera| a.target.iter().zip(b.target).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt();
    assert!((dist(cam, moved) - 20.0).abs() < 1e-6, "2 m a second for 10 ms: {}", dist(cam, moved));
    assert!(moved.target[1] > cam.target[1], "forward is where the view looks (north here)");
    let late = step(cam, fly, ahead, (0.0, 0.0), 5.0);
    assert!((dist(cam, late) - 2_000.0 * MAX_STEP).abs() < 1e-6, "a long pause flies as far as MAX_STEP");
    let fast = step(cam, fly, Keys { boost: true, ..ahead }, (0.0, 0.0), 0.01);
    assert!((dist(cam, fast) - 80.0).abs() < 1e-6, "Shift flies four times as fast");
    let stays = |c: Camera| dist(cam, c) < 1e-6 && (c.azimuth - cam.azimuth).abs() < 1e-9 && (c.elevation - cam.elevation).abs() < 1e-9;
    assert!(stays(step(cam, fly, Keys::default(), (0.0, 0.0), 0.01)), "no key, no look, no move");
    assert!(stays(step(cam, fly, ahead, (f32::NAN, 1.0), f64::NAN)), "hostile numbers move nothing");
}

#[test]
fn the_mouse_turns_the_view_about_the_eye_which_stands_still() {
    let (cam, fly) = (camera(), Fly { speed: 2_000.0 });
    let turned = step(cam, fly, Keys::default(), (100.0, 0.0), 0.0);
    assert_ne!(turned.azimuth, cam.azimuth, "it looks round");
    let (a, b) = (cam.eye().expect("an eye"), turned.eye().expect("an eye"));
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6), "the eye stood still: {a:?} {b:?}");
}

#[test]
fn the_speed_begins_to_cross_the_view_in_eight_seconds_and_the_wheel_sets_it_within_bounds() {
    assert_eq!(Fly::over(Some(80_000.0)).speed, 10_000.0);
    assert_eq!(Fly::over(Some(100.0)).speed, 500.0, "never slower than 0.5 m/s to begin with");
    assert_eq!(Fly::over(Some(f64::NAN)).speed, 2_500.0);
    assert_eq!(Fly::over(None).speed, 2_500.0);
    let fly = Fly { speed: 1_000.0 };
    assert!(fly.wheeled(50.0).speed > fly.speed && fly.wheeled(-50.0).speed < fly.speed);
    assert_eq!(fly.wheeled(1e9).speed, MAX_SPEED);
    assert_eq!(fly.wheeled(-1e9).speed, MIN_SPEED);
    assert_eq!(fly.wheeled(f32::NAN).speed, fly.speed, "a wheel that is no number changes nothing");
}
