//! Fly mode (FY, the top bar's Fly Mode) of the 3D view, after egui's `fly.rs`: W, A, S and D fly where the view looks, Q rises and E falls,
//! a drag looks round (Rune cannot hold the pointer in place, as egui's window does, so the mouse looks while the primary button is down),
//! the wheel sets the speed and Shift flies faster; Escape, FY or the button leave it, as leaving the 3D view or opening a dialog does.
//! The flight is the 3D view's only: a parallel view is turned to perspective as it begins, since it has no eye to fly. A camera view keeps
//! where it was left once it has been still (`orbit_camera.rs`), so a flight is one step to undo. A child of `app` so it reaches the
//! private handlers.

use rune::{Key, KeyEvent};

use super::App;
use crate::lang::t;
use crate::orbit::{Fly, fly};
use crate::views::ViewKind;

/// What the status bar says while it flies.
const HINT: &str = "Fly mode: W A S D fly, Q rises, E falls, drag to look round, the wheel sets the speed, Shift flies faster; Esc leaves";

impl App {
    /// Whether the 3D view is flown.
    pub fn orbit_flying(&self) -> bool {
        self.orbit.fly.is_some()
    }

    /// FY and the button: fly mode begins over the 3D view shown, or ends. Elsewhere it says it is the 3D view's. True: it was understood.
    pub fn orbit_fly_toggle(&mut self) -> bool {
        if self.orbit.fly.is_some() {
            self.orbit_fly_land();
            return true;
        }
        let ViewKind::View3D(_) = self.view else {
            self.message = Some(t("fly mode is for the 3D view: open it (3D) first").to_string());
            return true;
        };
        // A parallel view has no eye: it is seen in perspective first, as Revit's walk is.
        if self.orbit.lens.is_none() && !self.orbit_toggle_perspective() {
            return true;
        }
        let across = self.orbit.camera.map(|c| f64::from(self.orbit.size.0.max(self.orbit.size.1)) / c.scale);
        self.orbit.fly = Some(Fly::over(across));
        (self.orbit.fly_held, self.orbit.fly_look, self.orbit.fly_at) = (Default::default(), (0.0, 0.0), None);
        self.message = Some(t(HINT).to_string());
        true
    }

    /// Fly mode ends; the keys held are let go.
    fn orbit_fly_land(&mut self) {
        self.orbit.fly = None;
        (self.orbit.fly_held, self.orbit.fly_look, self.orbit.fly_at) = (Default::default(), (0.0, 0.0), None);
        self.message = Some(t("Fly mode off").to_string());
    }

    /// A key went down: a fly key is held, and Escape leaves. Whether fly mode took it; with Ctrl, Alt or Cmd down it is another's.
    pub fn orbit_fly_key(&mut self, key: &KeyEvent) -> bool {
        if self.orbit.fly.is_none() || key.mods.cmd || key.mods.ctrl || key.mods.alt || key.mods.logo {
            return false;
        }
        self.orbit.fly_held.boost = key.mods.shift;
        match &key.key {
            Key::Escape => {
                self.orbit_fly_land();
                true
            }
            Key::Text(text) => match (text.chars().next(), text.chars().count()) {
                (Some(c), 1) => self.orbit.fly_held.press(c, true),
                _ => false,
            },
            _ => false,
        }
    }

    /// A key came up: a fly key is let go. Whether it was one.
    pub fn orbit_fly_key_up(&mut self, key: &KeyEvent) -> bool {
        if self.orbit.fly.is_none() {
            return false;
        }
        self.orbit.fly_held.boost = key.mods.shift;
        match &key.key {
            Key::Text(text) => match (text.chars().next(), text.chars().count()) {
                (Some(c), 1) => self.orbit.fly_held.press(c, false),
                _ => false,
            },
            _ => false,
        }
    }

    /// The wheel in fly mode sets the speed and zooms nothing. `factor` is the wheel as the zoom reads it. Whether it was taken.
    pub fn orbit_fly_wheel(&mut self, factor: f32) -> bool {
        let Some(flying) = self.orbit.fly else { return false };
        // The zoom's factor is `exp(0.002 * points)`: the points are what the speed is set by.
        self.orbit.fly = Some(flying.wheeled(factor.ln() / 0.002));
        true
    }

    /// A press begins in the 3D view: in fly mode it is the look's, not a grip's. Whether it is.
    pub fn orbit_fly_begin(&mut self) -> bool {
        if self.orbit.fly.is_none() {
            return false;
        }
        self.orbit.fly_prev = (0.0, 0.0);
        true
    }

    /// The pointer has travelled `total` points since the press: the view looks round by what it moved since last. Whether fly mode took it.
    pub fn orbit_fly_look(&mut self, total: (f32, f32)) -> bool {
        if self.orbit.fly.is_none() {
            return false;
        }
        if total.0.is_finite() && total.1.is_finite() {
            let before = std::mem::replace(&mut self.orbit.fly_prev, total);
            self.orbit.fly_look = (self.orbit.fly_look.0 + total.0 - before.0, self.orbit.fly_look.1 + total.1 - before.1);
        }
        true
    }

    /// Whether the keys held are flying it now, so a frame is wanted soon again.
    pub fn orbit_fly_moving(&self) -> bool {
        self.orbit.fly.is_some() && self.orbit.fly_held.keys().moving()
    }

    /// Each frame: the camera flown for the time since the last, by the keys held and the look not yet flown. Whether it moved.
    pub fn orbit_fly_tick(&mut self) -> bool {
        let Some(flying) = self.orbit.fly else { return false };
        // A dialog takes the keys, and the mouse would go on turning the view behind it.
        if self.dialogs.any() {
            self.orbit_fly_land();
            return true;
        }
        let (keys, look) = (self.orbit.fly_held.keys(), std::mem::take(&mut self.orbit.fly_look));
        if !keys.moving() && look == (0.0, 0.0) {
            self.orbit.fly_at = None;
            return false;
        }
        let seconds = self.orbit.fly_at.replace(self.now).map_or(0.0, |before| self.now - before);
        let Some(cam) = self.orbit.camera else { return false };
        self.orbit.fly_to(fly::step(cam, flying, keys, look, seconds));
        self.ask_orbit();
        true
    }
}

#[cfg(test)]
#[path = "orbit_fly_tests.rs"]
mod tests;
