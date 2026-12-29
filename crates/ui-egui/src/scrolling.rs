//! What a hand with a trackpad does over a view, 3D views too: two fingers pan it (with Shift they orbit a 3D one) and a pinch zooms
//! it. A mouse's wheel zooms, always. Over a view drawn flat (a plan, a section, an elevation, a sheet, a drafting view, a family's
//! plan and elevations) Alt (Option on a Mac) with the primary button is the middle button, as `Orbit::navigate` makes it in 3D
//! (#459). The user may have two fingers zoom instead ([`TwoFingers`], Settings > Mouse and Trackpad).
//!
//! A scroll is fingers' only where the system says so, never by the size of its step, which a free-spinning wheel's shares: macOS
//! names what scrolled (a Magic Mouse is fingers too), Wayland counts a wheel's notches and gives fingers in points, and Windows is
//! asked for its precision touchpads' own reports ([`watch`]). X11, and a Windows trackpad that isn't a precision one, give both as
//! a wheel's: there two fingers zoom.
use bimcraft_i18n::msg;
use egui::{Context, Event, Id, MouseWheelSource, MouseWheelUnit, PointerButton, Ui, Vec2};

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

/// What a scroll that came as a wheel's was, as far as Windows' other messages tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scroll {
    #[default]
    Wheel,
    Fingers,
    /// Fingers' too, with Ctrl: how Windows gives a pinch, though no key is down.
    Pinch,
}

/// Tells a trackpad's scrolls from a wheel's by the messages round them, their times in milliseconds, which wrap. In doubt it is a
/// wheel's.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sorter {
    touchpad: Option<u32>,
    mouse: Option<u32>,
    /// The last scroll of fingers, which runs on for a while once they are lifted.
    fingers: Option<u32>,
}

/// How long after a message another still belongs with it.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const TOGETHER: u32 = 100;

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
impl Sorter {
    /// Fingers are on the trackpad.
    pub(crate) fn touchpad(&mut self, time: u32) {
        self.touchpad = Some(time);
    }

    /// A mouse turned its wheel.
    pub(crate) fn mouse(&mut self, time: u32) {
        self.mouse = Some(time);
    }

    /// A scroll: what it was. A mouse that says it turned its wheel did, though a palm rests on the trackpad.
    pub(crate) fn scroll(&mut self, time: u32, ctrl: bool) -> Scroll {
        let near = |at: Option<u32>| at.is_some_and(|at| time.wrapping_sub(at) <= TOGETHER);
        if near(self.mouse) || !(near(self.touchpad) || near(self.fingers)) {
            self.fingers = None;
            return Scroll::Wheel;
        }
        self.fingers = Some(time);
        if ctrl { Scroll::Pinch } else { Scroll::Fingers }
    }
}

/// What the last scroll was, as [`watch`] sorted it.
#[cfg(windows)]
static LAST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Has a window's event loop, about to be made, say which scrolls are a trackpad's. Only Windows needs asking.
pub fn watch<T: 'static>(builder: &mut egui_winit::winit::event_loop::EventLoopBuilder<T>) {
    #[cfg(windows)]
    {
        use egui_winit::windows_scroll::{Seen, watch};
        let mut sorter = Sorter::default();
        watch(builder, move |seen| match seen {
            Seen::Touchpad(time) => sorter.touchpad(time),
            Seen::Mouse(time) => sorter.mouse(time),
            Seen::Scroll { time, ctrl } => LAST.store(sorter.scroll(time, ctrl) as u8, std::sync::atomic::Ordering::Relaxed),
        });
    }
    #[cfg(not(windows))]
    let _ = builder;
}

/// What the system said the last scroll was, where it comes as a wheel's.
pub(crate) fn last() -> Scroll {
    #[cfg(windows)]
    match LAST.load(std::sync::atomic::Ordering::Relaxed) {
        1 => return Scroll::Fingers,
        2 => return Scroll::Pinch,
        _ => {}
    }
    Scroll::Wheel
}

/// What the window and its views tell each other between frames, kept by egui: a view is drawn far from the window's input.
#[derive(Clone, Copy, Debug, Default)]
struct Hand {
    two: TwoFingers,
    /// The last scroll came from fingers on a trackpad.
    fingers: bool,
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

/// Whether a scroll is fingers': macOS names what scrolled; elsewhere only Wayland gives points, for fingers, and notches for a
/// wheel; and notches are as the system `said`.
fn by_fingers(source: MouseWheelSource, unit: MouseWheelUnit, said: Scroll) -> bool {
    match source {
        MouseWheelSource::Trackpad | MouseWheelSource::Momentum => true,
        MouseWheelSource::Wheel => false,
        MouseWheelSource::Unknown => unit == MouseWheelUnit::Point || said != Scroll::Wheel,
    }
}

/// A frame's `events` from the window, before egui has them, their scrolls what the system `said`: notes what scrolled, and makes
/// Alt and the primary button over a flat view the middle button until it comes up, so every tool there takes it as that one.
/// Shift is still held for a 3D view, which asks the keyboard and not the scroll.
pub(crate) fn take(ctx: &Context, events: &mut [Event], said: Scroll) {
    hand(ctx, |h| {
        for event in events {
            match event {
                Event::MouseWheel { source, unit, modifiers, .. } => {
                    h.fingers = by_fingers(*source, *unit, said);
                    // egui zooms by a scroll with Ctrl held.
                    if h.fingers && said == Scroll::Pinch {
                        (modifiers.ctrl, modifiers.command) = (true, true);
                    }
                    // egui makes Shift and a scroll sideways, both ways in one: fingers that orbit need the two.
                    if h.over_3d && h.pans() {
                        modifiers.shift = false;
                    }
                }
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
