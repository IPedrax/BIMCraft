//! `bimcraft --cowork-host`: Co-Work hosted with no window, on a machine nobody sits at (a server, a Mac with no one logged in at its
//! screen). The project the arguments built is hosted as the window hosts it (`bimcraft_cowork::live::Hosting`, every address,
//! seen on the LAN, guests may edit); what happens is written to standard output, a line each, with a status line now and then,
//! and the shared project is saved to `--save` once it has changed and a while has passed. Knocks stay off: guests come in by
//! the code this prints.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bimcraft_core::engine::Session;
use bimcraft_cowork::live::{Happened, Hosting};
use bimcraft_cowork::{Code, DISCOVERY_PORT, HostConfig, PORT, Timing};
use serde_json::json;

/// A pass longer than this is written down, edit or not.
const SLOW_PASS_MS: f64 = 50.0;

/// How the headless host runs.
pub(crate) struct Options {
    /// The name guests see for the host.
    pub(crate) name: String,
    pub(crate) addr: SocketAddr,
    /// Whether it answers "who hosts?" on the LAN.
    pub(crate) discovery: Option<u16>,
    /// Where the shared project is saved, once it has changed and `save_every` has passed since the last save.
    pub(crate) save: Option<PathBuf>,
    pub(crate) save_every: Duration,
    /// Set as the host stops, once nothing is left to save.
    pub(crate) saved: Arc<AtomicBool>,
    /// How often a status line is written: who is in, how many elements, what is leased.
    pub(crate) status_every: Duration,
    pub(crate) timing: Timing,
}

impl Options {
    /// As the window hosts: every address, the usual port, seen on the LAN.
    pub(crate) fn new(name: String, save: Option<PathBuf>) -> Options {
        Options {
            name,
            addr: SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)),
            discovery: Some(DISCOVERY_PORT),
            save,
            save_every: Duration::from_secs(30),
            saved: Arc::default(),
            status_every: Duration::from_secs(60),
            timing: Timing::default(),
        }
    }
}

/// A flag that SIGTERM (`kill`, a service manager's stop) and Ctrl+C set, so the host saves and ends the session before it exits.
/// Once it has `saved`, one more ends the program there and then, whatever guest it still waits for; until then one more changes
/// nothing, or a second Ctrl+C would lose what the guests made. SIGHUP is left as it is: a host started with `nohup` goes on
/// when its terminal closes.
pub(crate) fn stop_on_signal(saved: &Arc<AtomicBool>) -> std::io::Result<Arc<AtomicBool>> {
    use signal_hook::consts::{SIGINT, SIGTERM};
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register_conditional_shutdown(signal, 0, Arc::clone(saved))?;
        signal_hook::flag::register(signal, Arc::clone(&stop))?;
    }
    Ok(stop)
}

/// Hosts `session`'s project until `keep_going` says stop (the program: until its signal, [`stop_on_signal`]), saying what
/// happens to `out`, then saves what the last save doesn't have. `started` is told the port and the code once guests can come in.
/// An error when it couldn't listen, or couldn't save at the end.
pub(crate) fn serve(
    session: &mut Session,
    o: &Options,
    out: &mut dyn Write,
    keep_going: &dyn Fn() -> bool,
    started: &mut dyn FnMut(u16, &Code),
) -> Result<(), String> {
    let config = HostConfig {
        addr: o.addr,
        version: bimcraft_cowork::live::VERSION.into(),
        name: o.name.clone(),
        project: session.model.name.clone(),
        discovery: o.discovery,
        timing: o.timing,
        wake: Arc::new(|| {}),
    };
    let mut hosting = Hosting::start(config, session).map_err(|e| format!("couldn't listen on {}: {e}", o.addr))?;
    hosting.edit = true;
    hosting.host().set_knocks(false);
    let begun = Instant::now();
    let port = hosting.host().port();
    let mut say = |text: &str| {
        let _ = writeln!(out, "[{:>8.1}s] {text}", begun.elapsed().as_secs_f64());
        let _ = out.flush();
    };
    say(&format!(
        "hosting \"{}\" ({} elements) as {} on port {port}, code {}",
        session.model.name,
        session.model.elements.len(),
        o.name,
        hosting.host().code()
    ));
    started(port, hosting.host().code());
    let mut saved = Arc::clone(&session.model);
    let (mut last_save, mut last_status) = (Instant::now(), Instant::now());
    while keep_going() {
        // How long the pass took, with each edit it carried: a guest waits that long for the host's answer.
        let at = Instant::now();
        let happened = hosting.pump(session);
        let took = at.elapsed().as_secs_f64() * 1000.0;
        for h in &happened {
            match h {
                Happened::Edited(..) => say(&format!("{} (pass {took:.0} ms)", describe(&hosting, h))),
                _ => say(&describe(&hosting, h)),
            }
        }
        if took >= SLOW_PASS_MS && !happened.iter().any(|h| matches!(h, Happened::Edited(..))) {
            say(&format!("slow pass: {took:.0} ms"));
        }
        if let Some(path) = &o.save
            && !Arc::ptr_eq(&saved, &session.model)
            && last_save.elapsed() >= o.save_every
        {
            // One that failed is tried again after `save_every`, edited since or not.
            if save(session, path, &mut say).is_ok() {
                saved = Arc::clone(&session.model);
            }
            last_save = Instant::now();
        }
        if last_status.elapsed() >= o.status_every {
            let people: Vec<String> = hosting.people().into_iter().map(|(n, name)| format!("{name} (#{n})")).collect();
            let taken = hosting.taken().map(|(n, what)| format!(", #{n} has the project for {what}")).unwrap_or_default();
            say(&format!(
                "status: {} in [{}], {} elements, {} leased{taken}",
                people.len(),
                people.join(", "),
                session.model.elements.len(),
                hosting.leases().len(),
            ));
            last_status = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    say("stopping");
    // Saved before the guests are told: one whose line hangs holds that up, and what stops the program (a service manager, Docker)
    // kills it when it takes long. A guest who has the project for a change of their own no longer keeps it from the save.
    session.project_held = None;
    let last = match &o.save {
        Some(path) if !Arc::ptr_eq(&saved, &session.model) => save(session, path, &mut say),
        _ => Ok(()),
    };
    o.saved.store(last.is_ok(), Ordering::SeqCst);
    hosting.end(session, "the host stopped");
    last?;
    say("stopped");
    Ok(())
}

/// Saves the shared project to `path` and says how it went.
fn save(session: &mut Session, path: &Path, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let at = Instant::now();
    let done = session.execute("save", &json!({"path": path})).map_err(|e| format!("couldn't save {}: {e}", path.display()));
    match &done {
        Ok(_) => say(&format!("saved {} in {:.1}s", path.display(), at.elapsed().as_secs_f64())),
        Err(why) => say(why),
    }
    done.map(|_| ())
}

/// A line for what happened: who, and what, without the ids of a big edit.
fn describe(hosting: &Hosting, h: &Happened) -> String {
    let who =
        |n: u32| hosting.people().into_iter().find(|(p, _)| *p == n).map(|(_, name)| format!("{name} (#{n})")).unwrap_or(format!("#{n}"));
    match h {
        Happened::Joined(name) => format!("joined: {name}"),
        Happened::Left(name, why) => format!("left: {name} ({why})"),
        Happened::Rejoined(name) => format!("came back: {name}"),
        Happened::Failed(why) => format!("failed: {why}"),
        Happened::Over(why) => format!("over: {why}"),
        Happened::Edited(n, ids) => {
            let shown: Vec<String> = ids.iter().take(8).map(|id| id.to_string()).collect();
            let more = if ids.len() > 8 { format!(" and {} more", ids.len() - 8) } else { String::new() };
            format!("edited by {}: {} element(s) [{}{more}]", who(*n), ids.len(), shown.join(", "))
        }
        Happened::ChatSay { name, text, .. } => {
            format!("chat from {name} (no assistant here): {}", text.chars().take(200).collect::<String>())
        }
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_cowork::live::Joined;
    use std::sync::Mutex;

    fn quick() -> Timing {
        Timing {
            ping: Duration::from_millis(200),
            silence: Duration::from_secs(5),
            handshake: Duration::from_secs(5),
            lockout: Duration::from_secs(1),
            frame: bimcraft_cowork::MAX_FRAME,
        }
    }

    #[test]
    fn a_headless_host_takes_a_guests_edit_says_so_and_saves_the_shared_project() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("shared.bimc");
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (save, halt) = (file.clone(), Arc::clone(&stop));
        let host = std::thread::spawn(move || {
            let mut session = Session::new();
            session.script(bimcraft_core::sample::SAMPLE).unwrap();
            let mut o = Options::new("Mac".into(), Some(save));
            (o.addr, o.discovery, o.save_every, o.status_every, o.timing) =
                (SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), None, Duration::ZERO, Duration::from_millis(50), quick());
            let mut out = Vec::new();
            serve(&mut session, &o, &mut out, &|| !halt.load(Ordering::Relaxed), &mut |port, code| tx.send((port, code.clone())).unwrap())
                .unwrap();
            String::from_utf8(out).unwrap()
        });
        let (port, code) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let (mut bo, model) =
            Joined::join_with(SocketAddr::from((Ipv4Addr::LOCALHOST, port)), &code, "Bo", quick(), Arc::new(|| {})).unwrap();
        let mut copy = Session::new();
        copy.adopt_shared(Arc::new(model));
        let made = bo.exec(&mut copy, "wall", &json!({"points": [[0, 40000], [6000, 40000]]})).unwrap();
        let id = made["ids"][0].as_u64().unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !bo.settled() {
            assert!(Instant::now() < until, "the host never answered");
            bo.pump(&mut copy);
            std::thread::sleep(Duration::from_millis(5));
        }
        // The save follows the edit within a pass or two.
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let mut opened = Session::new();
            if opened.execute("open", &json!({"path": file})).is_ok() && opened.model.elements.contains_key(id) {
                break;
            }
            assert!(Instant::now() < until, "the guest's wall never reached the saved file");
            std::thread::sleep(Duration::from_millis(50));
        }
        drop(bo);
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Relaxed);
        let said = host.join().unwrap();
        assert!(said.contains("code "), "{said}");
        assert!(said.contains("joined: Bo"), "{said}");
        assert!(said.contains("edited by Bo") && said.contains(" ms)"), "{said}");
        assert!(said.contains("status: 1 in [Bo"), "{said}");
        assert!(said.contains("saved "), "{said}");
        assert!(said.contains("stopped"), "{said}");
    }

    /// What the host has written so far.
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);

    impl Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Log {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }

        fn wait_for(&self, what: &str) {
            let until = Instant::now() + Duration::from_secs(10);
            while !self.text().contains(what) {
                assert!(Instant::now() < until, "no \"{what}\" in: {}", self.text());
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// How a host that [`host_a_wall`] ran went.
    struct Hosted {
        served: Result<(), String>,
        said: String,
        /// Whether the file was there when the guest heard the session was over.
        saved_first: bool,
        /// Whether the file has the guest's wall.
        has_wall: bool,
    }

    /// Hosts the sample house on this machine's address, saving to `save` every `save_every`, until `stop`; a guest puts a wall in
    /// it, and `then`, given what the host writes, has it stopped.
    fn host_a_wall(save: &Path, save_every: Duration, stop: Arc<AtomicBool>, saved: Arc<AtomicBool>, then: impl FnOnce(&Log)) -> Hosted {
        let (tx, rx) = std::sync::mpsc::channel();
        let log = Log::default();
        let (mut out, file) = (log.clone(), save.to_path_buf());
        let host = std::thread::spawn(move || {
            let mut session = Session::new();
            session.script(bimcraft_core::sample::SAMPLE).unwrap();
            let mut o = Options::new("Server".into(), Some(file));
            (o.addr, o.discovery, o.save_every, o.saved, o.timing) =
                (SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), None, save_every, saved, quick());
            serve(&mut session, &o, &mut out, &|| !stop.load(Ordering::Relaxed), &mut |port, code| tx.send((port, code.clone())).unwrap())
        });
        let (port, code) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let (mut bo, model) =
            Joined::join_with(SocketAddr::from((Ipv4Addr::LOCALHOST, port)), &code, "Bo", quick(), Arc::new(|| {})).unwrap();
        let mut copy = Session::new();
        copy.adopt_shared(Arc::new(model));
        bo.exec(&mut copy, "wall", &json!({"points": [[0, 40000], [6000, 40000]]})).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !bo.settled() {
            assert!(Instant::now() < until, "the host never answered");
            bo.pump(&mut copy);
            std::thread::sleep(Duration::from_millis(5));
        }
        let id = copy.model.elements.iter().map(|(id, _)| *id).max().unwrap();
        then(&log);
        let until = Instant::now() + Duration::from_secs(10);
        while !bo.pump(&mut copy).iter().any(|h| matches!(h, Happened::Over(_))) {
            assert!(Instant::now() < until, "the guest never heard the session was over");
            std::thread::sleep(Duration::from_millis(1));
        }
        let saved_first = save.exists();
        let served = host.join().unwrap();
        let mut opened = Session::new();
        let has_wall = opened.execute("open", &json!({"path": save})).is_ok() && opened.model.elements.contains_key(id);
        Hosted { served, said: log.text(), saved_first, has_wall }
    }

    /// In a process of its own for each signal: a signal once listened for no longer stops the process that runs the tests.
    #[test]
    fn a_signal_stops_the_host_once_it_has_saved_and_one_more_ends_it_there_and_then() {
        use signal_hook::consts::{SIGINT, SIGTERM};
        use signal_hook::low_level::raise;
        const SIGNAL: &str = "BIMCRAFT_TEST_STOP_SIGNAL";
        const SAVED: &str = "saved, and one more signal";
        let Ok(signal) = std::env::var(SIGNAL) else {
            for signal in [SIGINT, SIGTERM] {
                let test = "headless::tests::a_signal_stops_the_host_once_it_has_saved_and_one_more_ends_it_there_and_then";
                let ran = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", test, "--nocapture"])
                    .env(SIGNAL, signal.to_string())
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&ran.stdout);
                let ended = said.contains(SAVED) && !said.contains("test result");
                assert!(ran.status.success() && ended, "signal {signal}: {said}{}", String::from_utf8_lossy(&ran.stderr));
            }
            return;
        };
        let signal = signal.parse().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("shared.bimc");
        let saved = Arc::new(AtomicBool::new(false));
        let stop = stop_on_signal(&saved).unwrap();
        // No save comes round before the signal does: the wall reaches the file only as the host stops.
        let hosted = host_a_wall(&file, Duration::from_secs(3600), stop, saved, |_| {
            assert!(!file.exists());
            // Twice, as an impatient Ctrl+C: the second doesn't cost the guests the save.
            raise(signal).unwrap();
            raise(signal).unwrap();
        });
        hosted.served.unwrap();
        assert!(hosted.has_wall && hosted.saved_first, "{}", hosted.said);
        assert!(hosted.said.trim_end().ends_with("stopped"), "{}", hosted.said);
        drop(dir);
        println!("{SAVED}");
        raise(signal).unwrap();
        panic!("a signal after the save didn't end the program");
    }

    #[test]
    fn a_save_that_failed_is_tried_again_and_an_error_says_it_still_fails_as_the_host_stops() {
        let dir = tempfile::tempdir().unwrap();
        // The folder isn't there yet, so every save fails.
        let folder = dir.path().join("later");
        let file = folder.join("shared.bimc");
        let host = |then: &dyn Fn(&Log)| {
            let stop = Arc::new(AtomicBool::new(false));
            host_a_wall(&file, Duration::ZERO, Arc::clone(&stop), Arc::default(), |log| {
                log.wait_for("couldn't save ");
                then(log);
                stop.store(true, Ordering::Relaxed);
            })
        };
        let hosted = host(&|_| {});
        assert!(hosted.served.unwrap_err().contains("couldn't save"), "{}", hosted.said);

        // Nobody edits after the folder is there, and the host is still running as the save goes through.
        let hosted = host(&|log| {
            std::fs::create_dir(&folder).unwrap();
            log.wait_for("saved ");
        });
        hosted.served.unwrap();
        assert!(hosted.has_wall, "{}", hosted.said);
        assert_eq!(hosted.said.matches("saved ").count(), 1, "{}", hosted.said);
    }
}

#[cfg(test)]
mod probe {
    /// Joins a running host as the desktop does (its memory meter installed), and says how it went: `BIMCRAFT_PROBE=ADDR CODE`.
    #[test]
    #[ignore]
    fn join_a_running_host() {
        let Ok(probe) = std::env::var("BIMCRAFT_PROBE") else { return };
        let mut parts = probe.split_whitespace();
        let (addr, code) = (parts.next().unwrap().parse().unwrap(), bimcraft_cowork::Code::parse(parts.next().unwrap()).unwrap());
        bimcraft_core::memory::install(crate::meter());
        let at = std::time::Instant::now();
        match bimcraft_cowork::live::Joined::join(addr, &code, "Probe", std::sync::Arc::new(|| {})) {
            Ok((_, model)) => println!("joined in {:.1}s: {} elements", at.elapsed().as_secs_f64(), model.elements.len()),
            Err(e) => println!("failed in {:.1}s: {e}", at.elapsed().as_secs_f64()),
        }
    }
}

#[cfg(test)]
mod lag {
    use bimcraft_core::engine::Session;
    use bimcraft_cowork::HostConfig;
    use bimcraft_cowork::live::{Hosting, Joined};
    use serde_json::json;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    fn ms(at: Instant) -> f64 {
        at.elapsed().as_secs_f64() * 1000.0
    }

    /// Where a guest's click on the reference tower spends its time, without a window: `cargo test --release -p bimcraft
    /// a_guests_click_on_the_tower -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_guests_click_on_the_tower() {
        bimcraft_core::memory::install(crate::meter());
        let at = Instant::now();
        let mut solo = Session::new();
        solo.execute("tower", &json!({"annotation": true})).unwrap();
        println!("tower built in {:.0} ms, {} elements", ms(at), solo.model.elements.len());
        for i in 0..3 {
            let at = Instant::now();
            solo.execute("wall", &json!({"points": [[0, 400000 + i * 1000], [6000, 400000 + i * 1000]]})).unwrap();
            println!("solo wall {i}: {:.0} ms", ms(at));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let halt = Arc::clone(&stop);
        let host = std::thread::spawn(move || {
            let config = HostConfig {
                addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                version: bimcraft_cowork::live::VERSION.into(),
                name: "Mac".into(),
                project: "Tower".into(),
                discovery: None,
                timing: bimcraft_cowork::Timing::default(),
                wake: Arc::new(|| {}),
            };
            let mut hosting = Hosting::start(config, &mut solo).unwrap();
            tx.send((hosting.host().port(), hosting.host().code().clone())).unwrap();
            while !halt.load(Ordering::Relaxed) {
                let at = Instant::now();
                let h = hosting.pump(&mut solo);
                if h.iter().any(|h| matches!(h, bimcraft_cowork::live::Happened::Edited(..))) {
                    println!("  host pass with the edit: {:.0} ms", ms(at));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let (port, code) = rx.recv().unwrap();
        let at = Instant::now();
        let (mut bo, model) = Joined::join(SocketAddr::from((Ipv4Addr::LOCALHOST, port)), &code, "Bo", Arc::new(|| {})).unwrap();
        println!("joined in {:.0} ms", ms(at));
        let mut copy = Session::new();
        copy.adopt_shared(Arc::new(model));
        for i in 0..5 {
            let at = Instant::now();
            bo.exec(&mut copy, "wall", &json!({"points": [[0, 500000 + i * 1000], [6000, 500000 + i * 1000]]})).unwrap();
            let made = ms(at);
            let at = Instant::now();
            let mut pumps = Vec::new();
            while !bo.settled() {
                let p = Instant::now();
                bo.pump(&mut copy);
                let took = ms(p);
                if took > 5.0 {
                    pumps.push(format!("{took:.0}"));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            println!("guest wall {i}: made on the copy {made:.0} ms, answered and shown {:.0} ms (pumps over 5 ms: {pumps:?})", ms(at));
        }
        stop.store(true, Ordering::Relaxed);
        drop(bo);
        let _ = host.join();
    }
}
