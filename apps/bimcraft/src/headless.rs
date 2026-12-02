//! `bimcraft --cowork-host`: Co-Work hosted with no window, on a machine nobody sits at (a server, a Mac with no one logged in at its
//! screen). The project the arguments built is hosted as the window hosts it (`bimcraft_cowork::live::Hosting`, every address,
//! seen on the LAN, guests may edit); what happens is written to standard output, a line each, with a status line now and then,
//! and the shared project is saved to `--save` once it has changed and a while has passed. Knocks stay off: guests come in by
//! the code this prints.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bimcraft_core::engine::Session;
use bimcraft_cowork::live::{Happened, Hosting};
use bimcraft_cowork::{Code, DISCOVERY_PORT, HostConfig, PORT, Timing};
use serde_json::json;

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
            status_every: Duration::from_secs(60),
            timing: Timing::default(),
        }
    }
}

/// Hosts `session`'s project until `keep_going` says stop (the program: never; it is stopped by its signal, and the last save
/// is at most `save_every` old), saying what happens to `out`. `started` is told the port and the code once guests can come in.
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
        for h in hosting.pump(session) {
            say(&describe(&hosting, &h));
        }
        if let Some(path) = &o.save
            && !Arc::ptr_eq(&saved, &session.model)
            && last_save.elapsed() >= o.save_every
        {
            let at = Instant::now();
            match session.execute("save", &json!({"path": path})) {
                Ok(_) => say(&format!("saved {} in {:.1}s", path.display(), at.elapsed().as_secs_f64())),
                Err(e) => say(&format!("couldn't save {}: {e}", path.display())),
            }
            (saved, last_save) = (Arc::clone(&session.model), Instant::now());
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
    hosting.end(session, "the host stopped");
    if let Some(path) = &o.save
        && !Arc::ptr_eq(&saved, &session.model)
    {
        let _ = session.execute("save", &json!({"path": path}));
    }
    say("stopped");
    Ok(())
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
    use std::sync::atomic::{AtomicBool, Ordering};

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
        assert!(said.contains("edited by Bo"), "{said}");
        assert!(said.contains("status: 1 in [Bo"), "{said}");
        assert!(said.contains("saved "), "{said}");
        assert!(said.contains("stopped"), "{said}");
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
