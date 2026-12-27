//! Linux: the 3D mouse through spacenavd (FreeSpacenav's open-source driver), read from its Unix socket in the daemon's
//! protocol 0, the one it speaks to a client that asks for nothing: each event is eight native-endian 32-bit integers, the
//! first its kind. A motion (0) carries X, Y, Z, Rx, Ry and Rz and the milliseconds since the one before; a button's press
//! (1) or release (2) its number, which BIMCraft leaves to the daemon as the Windows reader leaves buttons to 3DxWare. Other
//! kinds come only to a client that asks for them, and are skipped.
//!
//! spacenavd scales an absolute axis's range to ±500 and gives every device's axes in its own frame, X right, Y up and Z away
//! from the user, which libspnav's clients (FreeCAD, Blender) read as well: it is the daemon that brings a device to that
//! frame (for 3Dconnexion's, `DF_SWAPYZ | DF_INVYZ` in its `dev.c`), and the user's settings there (`/etc/spnavrc`,
//! spnavcfg: inverted or swapped axes, sensitivity) apply to every application alike. [`device_frame`] only changes frames,
//! to the reader's: X right, Y toward the user, Z down, as FreeCAD's spacenavd reader does to its own. A cap held still sends nothing
//! (Linux's input layer drops a repeated value) and its return to rest comes as an event of zeros, so a reading holds until
//! the next one instead of going stale.

use std::ffi::OsString;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Mutex, Weak};
use std::time::{Duration, Instant};

use super::{Reading, normalized, note, shown};

/// How often to look for the daemon while it isn't there.
pub(super) const LOOK_EVERY: Duration = Duration::from_secs(2);
/// Full deflection, as spacenavd scales an absolute axis.
const FULL: f64 = 500.0;
/// One event: eight 32-bit integers.
const EVENT: usize = 32;
/// spacenavd's socket when no variable names another (libspnav's default; /run/spnav.sock on most systems).
const DEFAULT_SOCKET: &str = "/var/run/spnav.sock";

/// An event from the daemon.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    /// X, Y, Z, Rx, Ry and Rz in spacenavd's frame.
    Motion([i32; 6]),
    Button,
    Other,
}

/// What `event` says.
fn decode(event: &[u8; EVENT]) -> Event {
    let word = |k: usize| event.get(k * 4..k * 4 + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()).map_or(0, i32::from_ne_bytes);
    match word(0) {
        0 => Event::Motion([1, 2, 3, 4, 5, 6].map(word)),
        1 | 2 => Event::Button,
        _ => Event::Other,
    }
}

/// A motion's axes moved from spacenavd's frame (X right, Y up, Z away from the user) to the reader's (X right, Y toward the
/// user, Z down, and the turns about them), each a share of full deflection. A fixed change of frame, the same for every device.
fn device_frame([x, y, z, rx, ry, rz]: [i32; 6]) -> [f64; 6] {
    let share = |v: i32| f64::from(v) / FULL;
    [share(x), -share(z), -share(y), share(rx), -share(rz), -share(ry)]
}

/// The sockets to try, in libspnav's order: `SPNAV_SOCKET`, then `spnav.sock` in `XDG_RUNTIME_DIR`, then the default.
pub(super) fn socket_paths(var: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("SPNAV_SOCKET")
        .into_iter()
        .chain(set("XDG_RUNTIME_DIR").map(|dir| dir.join("spnav.sock")))
        .chain(std::iter::once(PathBuf::from(DEFAULT_SOCKET)))
        .collect()
}

/// Looks for the daemon every `every`, and reads it until it goes away; ends once the reader's owner has dropped it.
pub(super) fn look(paths: &[PathBuf], every: Duration, reading: &Weak<Mutex<Reading>>, wake: &(dyn Fn() + Send + Sync)) {
    note(|| format!("3D mouse: looking for spacenavd at {paths:?}"));
    while reading.strong_count() > 0 {
        if let Some((stream, path)) = paths.iter().find_map(|p| UnixStream::connect(p).ok().map(|s| (s, p))) {
            note(|| format!("3D mouse: connected to spacenavd at {}", path.display()));
            follow(stream, reading, wake);
            // Gone: its cap is at rest.
            let Some(alive) = reading.upgrade() else { return };
            if let Ok(mut r) = alive.lock() {
                *r = Reading::default();
            }
            wake();
        }
        std::thread::sleep(every);
    }
}

/// Reads the daemon's events until it closes the socket, or the reader's owner has dropped it.
fn follow(mut stream: impl Read, reading: &Weak<Mutex<Reading>>, wake: &(dyn Fn() + Send + Sync)) {
    let mut event = [0_u8; EVENT];
    let mut count = 0_u64;
    loop {
        if let Err(error) = stream.read_exact(&mut event) {
            note(|| format!("3D mouse: spacenavd closed ({error})"));
            return;
        }
        let Event::Motion(values) = decode(&event) else { continue };
        let Some(alive) = reading.upgrade() else { return };
        let axes = device_frame(values);
        if let Ok(mut r) = alive.lock() {
            r.hold(axes, Instant::now());
        }
        count += 1;
        note(|| format!("event #{count} {values:?} shares {} axes {}", shown(axes), shown(axes.map(normalized))));
        wake();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::os::unix::net::UnixListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::SpaceMouse;
    use super::*;

    /// An event as spacenavd writes it.
    fn event(words: [i32; 8]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_ne_bytes()).collect()
    }

    fn motion(axes: [i32; 6]) -> Vec<u8> {
        let [x, y, z, rx, ry, rz] = axes;
        event([0, x, y, z, rx, ry, rz, 16])
    }

    /// Waits up to five seconds for `done`.
    fn soon(done: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        done()
    }

    #[test]
    fn events_are_read_as_spacenavd_writes_them() {
        let packet = |words| <[u8; EVENT]>::try_from(event(words)).unwrap_or([0; EVENT]);
        assert_eq!(decode(&packet([0, 1, -2, 3, -4, 5, -500, 16])), Event::Motion([1, -2, 3, -4, 5, -500]));
        assert_eq!(decode(&packet([1, 0, 0, 0, 0, 0, 0, 0])), Event::Button);
        assert_eq!(decode(&packet([2, 3, 0, 0, 0, 0, 0, 0])), Event::Button);
        // A device added, a setting, a raw axis, or a kind newer than this reader: skipped.
        for kind in [3, 4, 5, 6, 99, -1] {
            assert_eq!(decode(&packet([kind, 9, 9, 9, 9, 9, 9, 9])), Event::Other);
        }
    }

    #[test]
    fn spacenavd_s_frame_is_turned_back_into_the_device_s() {
        // Pushed right: +X in both. Pressed down: spacenavd's -Y (up is +), the reader's +Z (down is +). Pulled toward the
        // user: spacenavd's -Z, the reader's +Y. Twisted: spacenavd's Ry is the reader's -Rz; rolled: its Rz the reader's -Ry.
        // Tilted: Rx in both.
        assert_eq!(device_frame([500, 0, 0, 0, 0, 0]), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(device_frame([0, -500, 0, 0, 0, 0]), [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        assert_eq!(device_frame([0, 0, -250, 0, 0, 0]), [0.0, 0.5, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(device_frame([0, 0, 0, 0, 500, 0]), [0.0, 0.0, 0.0, 0.0, 0.0, -1.0]);
        assert_eq!(device_frame([0, 0, 0, 0, 0, 500]), [0.0, 0.0, 0.0, 0.0, -1.0, 0.0]);
        assert_eq!(device_frame([0, 0, 0, -500, 0, 0]), [0.0, 0.0, 0.0, -1.0, 0.0, 0.0]);
    }

    #[test]
    fn the_socket_is_looked_for_where_libspnav_looks() {
        let vars = |set: &'static [(&'static str, &'static str)]| {
            move |name: &str| set.iter().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v))
        };
        let both = socket_paths(vars(&[("SPNAV_SOCKET", "/tmp/mine.sock"), ("XDG_RUNTIME_DIR", "/run/user/1000")]));
        assert_eq!(both, ["/tmp/mine.sock", "/run/user/1000/spnav.sock", DEFAULT_SOCKET].map(PathBuf::from));
        assert_eq!(socket_paths(vars(&[])), [PathBuf::from(DEFAULT_SOCKET)]);
        // An empty variable is no path.
        assert_eq!(socket_paths(vars(&[("SPNAV_SOCKET", ""), ("XDG_RUNTIME_DIR", "")])), [PathBuf::from(DEFAULT_SOCKET)]);
    }

    #[test]
    fn a_held_cap_holds_until_the_next_event_and_zeros_are_rest() {
        let reading = Arc::new(Mutex::new(Reading::default()));
        let woken = AtomicUsize::new(0);
        let wake = || {
            woken.fetch_add(1, Ordering::SeqCst);
        };
        let (mut daemon, client) = UnixStream::pair().unwrap_or_else(|e| panic!("{e}"));
        // Twisted and pressed down, a button, a kind the reader doesn't know, then half an event as the daemon goes.
        let mut sent = motion([0, -300, 0, 0, 400, 0]);
        sent.extend(event([1, 0, 0, 0, 0, 0, 0, 0]));
        sent.extend(event([7, 1, 2, 3, 4, 5, 6, 7]));
        sent.extend(&motion([500, 0, 0, 0, 0, 0])[..12]);
        daemon.write_all(&sent).unwrap_or_else(|e| panic!("{e}"));
        drop(daemon);
        follow(client, &Arc::downgrade(&reading), &wake);
        assert_eq!(woken.load(Ordering::SeqCst), 1, "one motion woke the window; the rest were skipped");
        let r = *reading.lock().unwrap_or_else(|e| panic!("{e}"));
        // Long after the event, the cap still reads as held: down and twisted, the device's +Z and -Rz.
        let m = r.motion(Instant::now() + Duration::from_secs(10));
        assert!(m.translation[2] > 0.5 && m.rotation[2] < -0.7 && m.translation[0] == 0.0, "{m:?}");
        // Back to rest: an event of zeros.
        let (mut daemon, client) = UnixStream::pair().unwrap_or_else(|e| panic!("{e}"));
        daemon.write_all(&motion([0; 6])).unwrap_or_else(|e| panic!("{e}"));
        drop(daemon);
        follow(client, &Arc::downgrade(&reading), &wake);
        assert!(reading.lock().unwrap_or_else(|e| panic!("{e}")).motion(Instant::now()).at_rest());
    }

    #[test]
    fn the_reader_finds_the_daemon_follows_it_and_finds_it_again() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("spnav.sock");
        let listener = UnixListener::bind(&path).unwrap_or_else(|e| panic!("{e}"));
        let mouse = SpaceMouse { reading: Arc::new(Mutex::new(Reading::default())) };
        let weak = Arc::downgrade(&mouse.reading);
        let paths = vec![dir.path().join("missing.sock"), path];
        let reader = std::thread::spawn(move || look(&paths, Duration::from_millis(20), &weak, &|| {}));

        // Pulled toward the user: the device's +Y, which zooms in.
        let (mut daemon, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
        daemon.write_all(&motion([0, 0, -400, 0, 0, 0])).unwrap_or_else(|e| panic!("{e}"));
        assert!(soon(|| mouse.motion().is_some_and(|m| m.translation[1] > 0.7)), "{:?}", mouse.motion());
        // The daemon goes: the cap is at rest.
        drop(daemon);
        assert!(soon(|| mouse.motion().is_none()));
        // It comes back: the reader connects again. Pushed right.
        let (mut daemon, _) = listener.accept().unwrap_or_else(|e| panic!("{e}"));
        daemon.write_all(&motion([450, 0, 0, 0, 0, 0])).unwrap_or_else(|e| panic!("{e}"));
        assert!(soon(|| mouse.motion().is_some_and(|m| m.translation[0] > 0.8)), "{:?}", mouse.motion());

        // The window drops its reader: the thread ends when the daemon next speaks or goes.
        drop(mouse);
        drop(daemon);
        assert!(soon(|| reader.is_finished()), "the reader's thread ended");
    }

    #[test]
    fn without_a_daemon_the_cap_is_at_rest_and_the_thread_ends_with_the_reader() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let mouse = SpaceMouse { reading: Arc::new(Mutex::new(Reading::default())) };
        let weak = Arc::downgrade(&mouse.reading);
        let paths = vec![dir.path().join("spnav.sock")];
        let reader = std::thread::spawn(move || look(&paths, Duration::from_millis(20), &weak, &|| {}));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(mouse.motion(), None);
        assert!(!reader.is_finished(), "it keeps looking");
        drop(mouse);
        assert!(soon(|| reader.is_finished()));
    }
}
