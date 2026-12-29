//! BIMCraft's addition, not egui-winit's: what a Windows scroll came from.
//!
//! Windows gives a program a trackpad's two fingers as the messages a mouse wheel makes (`WM_MOUSEWHEEL`), and winit passes on only
//! those. What tells them apart is raw input: a precision touchpad reports its contacts under its own HID usage (page `0x0D`,
//! usage `0x05`), and a mouse's wheel comes from a device with a handle. This reads both as the messages pass, before winit
//! dispatches them, and changes and holds back none. What they add up to is the caller's to say.

#![allow(unsafe_code)] // Talking to Windows

use core::ffi::c_void;
use core::mem::zeroed;
use core::ptr::{null_mut, from_mut};

use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_HEADER, RID_INPUT, RIM_TYPEHID, RIM_TYPEMOUSE,
    RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, RI_MOUSE_HWHEEL, RI_MOUSE_WHEEL, WM_INPUT, WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
use winit::platform::windows::EventLoopBuilderExtWindows as _;

/// `WM_MOUSEWHEEL`'s flag for Ctrl, which a trackpad's pinch carries too.
const MK_CONTROL: usize = 0x0008;

/// A message about scrolling, and its time in milliseconds, which wraps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Fingers are on a precision touchpad.
    Touchpad(u32),
    /// A mouse turned its wheel.
    Mouse(u32),
    /// The scroll winit is about to pass on; `ctrl`, whether it carries Ctrl.
    Scroll { time: u32, ctrl: bool },
}

/// Tells `each` what every scroll of `builder`'s event loop came with.
pub fn watch<T: 'static>(builder: &mut winit::event_loop::EventLoopBuilder<T>, mut each: impl FnMut(Seen) + 'static) {
    let mut asked = false;
    builder.with_msg_hook(move |msg| {
        if !asked {
            asked = true;
            ask();
        }
        // SAFETY: winit hands the hook the message it has just taken from the queue, alive for the call.
        if let Some(msg) = unsafe { msg.cast::<MSG>().as_ref() }
            && let Some(seen) = read(msg)
        {
            each(seen);
        }
        false // winit dispatches it, as ever
    });
}

/// Asks Windows for touchpads' reports while one of this thread's windows has the keyboard. Refused, a scroll is a wheel's.
fn ask() {
    let device = RAWINPUTDEVICE { usUsagePage: 0x0D, usUsage: 0x05, dwFlags: 0, hwndTarget: null_mut() };
    // SAFETY: one device, of the size given.
    if unsafe { RegisterRawInputDevices(&raw const device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        log::debug!("No touchpad reports: a trackpad's scroll is taken as a wheel's");
    }
}

fn read(msg: &MSG) -> Option<Seen> {
    match msg.message {
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(Seen::Scroll { time: msg.time, ctrl: msg.wParam & MK_CONTROL != 0 }),
        WM_INPUT => {
            let handle = msg.lParam as HRAWINPUT;
            // SAFETY: a plain C structure, whose fields may all be zero.
            let mut header: RAWINPUTHEADER = unsafe { zeroed() };
            if !data(handle, RID_HEADER, from_mut(&mut header).cast(), size_of::<RAWINPUTHEADER>()) {
                return None;
            }
            match header.dwType {
                // Touchpads are the only HID devices asked for.
                RIM_TYPEHID => Some(Seen::Touchpad(msg.time)),
                // What Windows makes up itself, a trackpad's scroll among it, has no device.
                RIM_TYPEMOUSE if !header.hDevice.is_null() => {
                    // SAFETY: as above.
                    let mut raw: RAWINPUT = unsafe { zeroed() };
                    if !data(handle, RID_INPUT, from_mut(&mut raw).cast(), size_of::<RAWINPUT>()) {
                        return None;
                    }
                    // SAFETY: the header says it is a mouse's, and every reading of its buttons is a number.
                    let buttons = u32::from(unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags });
                    (buttons & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0).then_some(Seen::Mouse(msg.time))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Copies what `command` names of `handle`'s raw input into the `room` bytes at `to`: whether it fitted.
fn data(handle: HRAWINPUT, command: u32, to: *mut c_void, room: usize) -> bool {
    let mut size = room as u32;
    // SAFETY: `to` has `size` bytes, and Windows writes no more; a handle gone stale is an error it returns.
    let got = unsafe { GetRawInputData(handle, command, to, &raw mut size, size_of::<RAWINPUTHEADER>() as u32) };
    got != u32::MAX && got != 0
}
