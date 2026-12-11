//! Fly mode (FY) of the 3D view, pure: how fast it flies, the keys held, and the camera one step of a flight makes, after egui's `fly.rs`.
//! W and S fly forward and back where the view looks, A and D to the side, Q rises and E falls; the mouse looks round, the eye standing
//! still; the wheel sets how fast it flies and Shift flies faster. The camera is the core's (`Camera::flown`).

use bimcraft_core::view3d::Camera;

/// How far the view turns for a point the mouse moves, degrees.
const LOOK_DEGREES: f64 = 0.15;
/// The longest a frame flies for, seconds: the first frame after a pause flies no further than a 50 ms one.
pub const MAX_STEP: f64 = 0.05;
/// How much faster Shift flies.
const BOOST: f64 = 4.0;
/// The speeds it flies at, mm a second: the slowest and the fastest the wheel sets.
pub const MIN_SPEED: f64 = 100.0;
pub const MAX_SPEED: f64 = 200_000.0;
/// How much faster a wheel notch (about 50 points) makes it.
const NOTCH: f64 = 1.25;

/// The view flying: how fast, mm a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fly {
    pub speed: f64,
}

impl Fly {
    /// As it begins over a view that shows `across` mm of the model: fast enough to cross it in about eight seconds.
    pub fn over(across: Option<f64>) -> Fly {
        let speed = match across {
            Some(a) if a.is_finite() => (a / 8.0).clamp(500.0, 20_000.0),
            _ => 2_500.0,
        };
        Fly { speed }
    }

    /// The speed after the wheel turned `wheel` points (up is faster).
    pub fn wheeled(self, wheel: f32) -> Fly {
        let speed = self.speed * NOTCH.powf(f64::from(wheel) / 50.0);
        // Infinity is the fastest it flies; a wheel that is no number changes nothing.
        Fly { speed: if speed.is_nan() { self.speed } else { speed.clamp(MIN_SPEED, MAX_SPEED) } }
    }
}

/// The keys of a frame: ahead (W 1, S -1), to the right (D 1, A -1), up (Q 1, E -1), and Shift.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keys {
    pub ahead: f64,
    pub aside: f64,
    pub rise: f64,
    pub boost: bool,
}

impl Keys {
    pub fn moving(&self) -> bool {
        self.ahead != 0.0 || self.aside != 0.0 || self.rise != 0.0
    }
}

/// The fly keys held now: a key that goes down is held until its release comes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    w: bool,
    a: bool,
    s: bool,
    d: bool,
    q: bool,
    e: bool,
    pub boost: bool,
}

impl Held {
    /// Whether `c`, in either case, is one of the fly keys; if it is, it is held (`down`) or let go.
    pub fn press(&mut self, c: char, down: bool) -> bool {
        let key = match c.to_ascii_lowercase() {
            'w' => &mut self.w,
            'a' => &mut self.a,
            's' => &mut self.s,
            'd' => &mut self.d,
            'q' => &mut self.q,
            'e' => &mut self.e,
            _ => return false,
        };
        *key = down;
        true
    }

    pub fn keys(&self) -> Keys {
        let axis = |plus: bool, minus: bool| f64::from(i8::from(plus) - i8::from(minus));
        Keys { ahead: axis(self.w, self.s), aside: axis(self.d, self.a), rise: axis(self.q, self.e), boost: self.boost }
    }
}

/// `cam` flown for `seconds` at `fly`'s speed with `keys` held, and turned as the mouse moved `look` points.
pub fn step(cam: Camera, fly: Fly, keys: Keys, look: (f32, f32), seconds: f64) -> Camera {
    let s = if seconds.is_finite() { seconds.clamp(0.0, MAX_STEP) } else { 0.0 };
    let far = fly.speed * s * if keys.boost { BOOST } else { 1.0 };
    let (dx, dy) = (f64::from(look.0), f64::from(look.1));
    let (dx, dy) = if dx.is_finite() && dy.is_finite() { (dx, dy) } else { (0.0, 0.0) };
    cam.flown([keys.ahead * far, keys.aside * far, keys.rise * far], -dx * LOOK_DEGREES, dy * LOOK_DEGREES)
}

#[cfg(test)]
mod tests;
