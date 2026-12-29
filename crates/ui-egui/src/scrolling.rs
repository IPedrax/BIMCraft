//! What a hand with a trackpad does over a view, 3D views too: two fingers pan it (with Shift they orbit a 3D one) and a pinch zooms
//! it. A mouse's wheel zooms, always. Over a view drawn flat (a plan, a section, an elevation, a sheet, a drafting view, a family's
//! plan and elevations) Alt (Option on a Mac) with the primary button is the middle button, as `Orbit::navigate` makes it in 3D
//! (#459). The user may have two fingers zoom instead ([`TwoFingers`], Settings > Mouse and Trackpad).
//!
//! A scroll is fingers' only where the system says so, never by the size of its step, which a free-spinning wheel's shares: macOS
//! names what scrolled (a Magic Mouse is fingers too), and Wayland counts a wheel's notches and gives fingers in points. X11 and
//! Windows give both as a wheel's: there two fingers zoom.
use bimcraft_i18n::msg;
use egui::{Context, Event, Id, MouseWheelSource, MouseWheelUnit, PointerButton, TouchPhase, Ui, Vec2};

/// What two fingers on a trackpad do over a view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TwoFingers {
    #[default]
    Pan,
    Zoom,
}

impl TwoFingers {
    pub const ALL: [TwoFingers; 2] = [TwoFingers::Pan, TwoFingers::Zoom];

    /// What the interface calls it.
    pub fn name(self) -> &'static str {
        match self {
            TwoFingers::Pan => msg!("Pan"),
            TwoFingers::Zoom => msg!("Zoom"),
        }
    }

    /// What the settings file keeps it as.
    pub fn key(self) -> &'static str {
        match self {
            TwoFingers::Pan => "pan",
            TwoFingers::Zoom => "zoom",
        }
    }

    pub fn from_key(key: &str) -> Option<TwoFingers> {
        TwoFingers::ALL.into_iter().find(|f| f.key() == key)
    }
}

/// What the window and its views tell each other between frames, kept by egui: a view is drawn far from the window's input.
#[derive(Clone, Copy, Debug, Default)]
struct Hand {
    two: TwoFingers,
    /// The last scroll came from fingers on a trackpad.
    fingers: bool,
    /// Fingers are on the trackpad, scrolling (macOS).
    touching: bool,
    /// The pointer was over a flat view last frame.
    over: bool,
    /// The pointer was over a 3D view last frame.
    over_3d: bool,
    /// Alt and the primary button are down as the middle one.
    stands: bool,
}

impl Hand {
    fn pans(self) -> bool {
        self.fingers && self.two == TwoFingers::Pan
    }
}

fn hand<R>(ctx: &Context, with: impl FnOnce(&mut Hand) -> R) -> R {
    ctx.data_mut(|d| with(d.get_temp_mut_or_default::<Hand>(Id::unique("flat-view-hand"))))
}

/// Hands the user's choice to the views about to be drawn.
pub(crate) fn give(ctx: &Context, two: TwoFingers) {
    hand(ctx, |h| h.two = two);
}

/// Whether this system tells a trackpad from a mouse's wheel, as far as is known before either scrolls.
pub(crate) fn told() -> bool {
    cfg!(not(windows)) && (cfg!(target_os = "macos") || std::env::var_os("WAYLAND_DISPLAY").is_some())
}

/// Whether a scroll is fingers'. macOS names what scrolled, but calls a wheel with a driver that smooths it a trackpad too: only
/// fingers' has a beginning, so it is theirs when it is part of a gesture that began (`touching`). Elsewhere only Wayland gives
/// points, for fingers, and notches for a wheel.
fn by_fingers(source: MouseWheelSource, unit: MouseWheelUnit, touching: bool) -> bool {
    match source {
        MouseWheelSource::Trackpad => touching,
        MouseWheelSource::Momentum => true,
        MouseWheelSource::Wheel => false,
        MouseWheelSource::Unknown => unit == MouseWheelUnit::Point,
    }
}

/// A frame's `events` from the window, before egui has them: notes what scrolled, and makes
/// Alt and the primary button over a flat view the middle button until it comes up, so every tool there takes it as that one.
/// Shift is still held for a 3D view, which asks the keyboard and not the scroll.
pub(crate) fn take(ctx: &Context, events: &mut [Event]) {
    hand(ctx, |h| {
        for event in events {
            match event {
                Event::MouseWheel { source, unit, phase, modifiers, .. } => {
                    h.touching |= *phase == TouchPhase::Start;
                    h.fingers = by_fingers(*source, *unit, h.touching);
                    h.touching &= !matches!(phase, TouchPhase::End | TouchPhase::Cancel);
                    // egui makes Shift and a scroll sideways, both ways in one: fingers that orbit need the two.
                    if h.over_3d && h.pans() {
                        modifiers.shift = false;
                    }
                }
                // The end of a gesture under way goes to another window.
                Event::WindowFocused(false) => h.touching = false,
                Event::PointerButton { button, pressed, modifiers, .. } if *button == PointerButton::Primary => {
                    if *pressed {
                        h.stands = h.over && modifiers.alt;
                    }
                    if h.stands {
                        *button = PointerButton::Middle;
                        h.stands = *pressed;
                    }
                }
                _ => {}
            }
        }
        // The view under the pointer says so again as it is drawn.
        (h.over, h.over_3d) = (false, false);
    });
}

/// The pointer is over a flat view this frame.
pub(crate) fn over(ctx: &Context) {
    hand(ctx, |h| h.over = true);
}

/// The pointer is over a 3D view this frame.
pub(crate) fn over_3d(ctx: &Context) {
    hand(ctx, |h| h.over_3d = true);
}

/// This frame's scroll over a view: how far it pans, in points, and how much of it (points too) zooms.
pub(crate) fn read(ui: &Ui) -> (Vec2, f32) {
    let delta = ui.input(|i| i.smooth_scroll_delta);
    if hand(ui.ctx(), |h| h.pans()) && delta.is_finite() { (delta, 0.0) } else { (Vec2::ZERO, delta.y) }
}
